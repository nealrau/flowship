-- FlowShip cloud service: storage in Postgres, reached only through
-- public.flowship_rpc(op, args) over the database's REST interface.
--
-- Why this shape: the service runs as short-lived instances (no disk, several
-- at once), so its storage is a database it reaches over HTTPS with no driver.
-- The database may also hold other products. So:
--   * Every table is in the private schema "flowship": no grant to the public
--     roles, row level security on with no policy.
--   * One function is exposed, public.flowship_rpc. It refuses a call that
--     does not carry the service's own token in the header x-flowship-token.
--     Only the SHA-256 of a token is stored (flowship.service_tokens), so the
--     token cannot be read back from the database.
--   * The service's credential reaches FlowShip's own functions and nothing
--     else in this database, and each token may run only its own kind of work
--     (flowship.role_ops): the service cannot give grants, the owner's token
--     cannot make sessions.
-- It keeps counts only: no prompts, no replies, no names, no email addresses.
-- Rate limit keys arrive as keyed hashes, never as addresses.
-- Times are milliseconds since 1970 as the service's clock gave them, and
-- money is a double, both as in the SQLite storage (src/db.mjs), so the two
-- give the same results.
-- Safe to run again: every statement is "if not exists" or "create or replace".

create schema if not exists flowship;
revoke all on schema flowship from public;
revoke all on schema flowship from anon, authenticated;

create table if not exists flowship.service_tokens (
  hash text primary key check (hash ~ '^[0-9a-f]{64}$'),
  label text not null,
  -- What a token may do: 'service' (the running service), 'owner' (grants and
  -- totals from the owner's computer), 'test' (every op; registered only while
  -- the live test runs).
  role text not null default 'service' check (role in ('service', 'owner', 'test')),
  created_at timestamptz not null default now()
);
alter table flowship.service_tokens add column if not exists role text not null default 'service';
create table if not exists flowship.accounts (
  id text primary key,
  subject_hash text not null unique,
  created_at bigint not null,
  stripe_customer text unique,
  subscription_id text,
  subscription_status text,
  premium integer not null default 0,
  past_due_since bigint,
  updated_at bigint not null
);
create table if not exists flowship.sessions (
  token_hash text primary key,
  account_id text not null references flowship.accounts(id),
  kind text not null,
  created_at bigint not null,
  expires_at bigint not null
);
create index if not exists sessions_expires on flowship.sessions (expires_at);
create index if not exists sessions_account on flowship.sessions (account_id);
create table if not exists flowship.oauth_states (
  state_hash text primary key,
  verifier text not null,
  nonce text not null,
  client text not null,
  app_port integer,
  app_state text,
  app_challenge text,
  expires_at bigint not null
);
create index if not exists oauth_states_expires on flowship.oauth_states (expires_at);
create table if not exists flowship.app_codes (
  code_hash text primary key,
  account_id text not null,
  challenge text not null,
  expires_at bigint not null
);
create index if not exists app_codes_expires on flowship.app_codes (expires_at);
create table if not exists flowship.webhook_events (
  id text primary key,
  type text not null,
  received_at bigint not null
);
create table if not exists flowship.buckets (
  account_id text primary key,
  level double precision not null,
  at bigint not null
);
create table if not exists flowship.usage (
  account_id text not null,
  day text not null,
  requests bigint not null default 0,
  input_tokens bigint not null default 0,
  cached_tokens bigint not null default 0,
  cache_write_tokens bigint not null default 0,
  output_tokens bigint not null default 0,
  cost_usd double precision not null default 0,
  paced bigint not null default 0,
  overage_usd double precision not null default 0,
  primary key (account_id, day)
);
create table if not exists flowship.reservations (
  id text primary key,
  account_id text not null,
  amount double precision not null,
  created_at bigint not null
);
create index if not exists reservations_account on flowship.reservations (account_id);
-- What one process kept in memory, now shared by every instance.
create table if not exists flowship.rate_windows (
  key text primary key,
  count integer not null,
  until bigint not null
);
create index if not exists rate_windows_until on flowship.rate_windows (until);
create table if not exists flowship.leases (
  key text primary key,
  holder text not null,
  until bigint not null
);
create table if not exists flowship.sticky (
  key text primary key,
  tier integer not null,
  until bigint not null
);
create index if not exists sticky_until on flowship.sticky (until);
-- Premium given by the owner without a payment (scripts/grant.mjs). A note says why; never a name or an email.
create table if not exists flowship.grants (
  account_id text primary key,
  note text,
  created_at bigint not null
);

alter table flowship.service_tokens enable row level security;
alter table flowship.accounts enable row level security;
alter table flowship.sessions enable row level security;
alter table flowship.oauth_states enable row level security;
alter table flowship.app_codes enable row level security;
alter table flowship.webhook_events enable row level security;
alter table flowship.buckets enable row level security;
alter table flowship.usage enable row level security;
alter table flowship.reservations enable row level security;
alter table flowship.rate_windows enable row level security;
alter table flowship.leases enable row level security;
alter table flowship.sticky enable row level security;
alter table flowship.grants enable row level security;

-- Helpers -------------------------------------------------------------------

create or replace function flowship.bad_arguments() returns void
language plpgsql set search_path = '' as $$
begin
  raise exception 'bad arguments' using errcode = 'PT400';
end $$;

-- The level at now_ms after refilling (never above the capacity). As levelAt in src/bucket.mjs.
create or replace function flowship.level_at(lvl double precision, at_ms bigint, now_ms bigint, capacity double precision, refill_per_ms double precision)
returns double precision language sql immutable set search_path = '' as $$
  select case when lvl is null then capacity
              else least(capacity, lvl + greatest(0, now_ms - at_ms) * refill_per_ms) end
$$;

-- Charges cost in full: the level may go below zero. Returns the new level.
create or replace function flowship.charge(acc text, cost double precision, now_ms bigint, capacity double precision, refill_per_ms double precision)
returns double precision language plpgsql set search_path = '' as $$
declare
  b record;
  lvl double precision;
begin
  select x.level, x.at into b from flowship.buckets x where x.account_id = acc;
  if found then lvl := flowship.level_at(b.level, b.at, now_ms, capacity, refill_per_ms);
  else lvl := capacity;
  end if;
  lvl := lvl - cost;
  insert into flowship.buckets (account_id, level, at) values (acc, lvl, now_ms)
    on conflict (account_id) do update set level = excluded.level, at = excluded.at;
  return lvl;
end $$;

create or replace function flowship.add_usage(acc text, u jsonb) returns void
language sql set search_path = '' as $$
  insert into flowship.usage as t (account_id, day, requests, input_tokens, cached_tokens, cache_write_tokens, output_tokens, cost_usd, paced, overage_usd)
  values (
    acc, u->>'day',
    coalesce(round((u->>'requests')::numeric)::bigint, 1),
    coalesce(round((u->>'input_tokens')::numeric)::bigint, 0),
    coalesce(round((u->>'cached_tokens')::numeric)::bigint, 0),
    coalesce(round((u->>'cache_write_tokens')::numeric)::bigint, 0),
    coalesce(round((u->>'output_tokens')::numeric)::bigint, 0),
    coalesce((u->>'cost_usd')::double precision, 0),
    coalesce(round((u->>'paced')::numeric)::bigint, 0),
    coalesce((u->>'overage_usd')::double precision, 0)
  )
  on conflict (account_id, day) do update set
    requests = t.requests + excluded.requests,
    input_tokens = t.input_tokens + excluded.input_tokens,
    cached_tokens = t.cached_tokens + excluded.cached_tokens,
    cache_write_tokens = t.cache_write_tokens + excluded.cache_write_tokens,
    output_tokens = t.output_tokens + excluded.output_tokens,
    cost_usd = t.cost_usd + excluded.cost_usd,
    paced = t.paced + excluded.paced,
    overage_usd = t.overage_usd + excluded.overage_usd
$$;

-- One account's pacing steps run one after another, on every instance.
create or replace function flowship.lock_bucket(acc text) returns void
language sql set search_path = '' as $$
  select pg_advisory_xact_lock(hashtextextended('flowship:bucket:' || acc, 0))
$$;

-- Operations: each takes one JSON object and returns JSON --------------------

create or replace function flowship.op_ping(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object('ok', true)
$$;

-- Accounts
create or replace function flowship.op_account_by_subject(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select to_jsonb(t) from flowship.accounts t where t.subject_hash = a->>'subject_hash'
$$;
create or replace function flowship.op_account_by_id(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select to_jsonb(t) from flowship.accounts t where t.id = a->>'id'
$$;
create or replace function flowship.op_account_by_customer(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select to_jsonb(t) from flowship.accounts t where t.stripe_customer = a->>'customer'
$$;
-- A second account for the same subject is refused by the unique index (SQLSTATE 23505).
create or replace function flowship.op_insert_account(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'id' is null or a->>'subject_hash' is null or a->>'now' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.accounts (id, subject_hash, created_at, updated_at)
    values (a->>'id', a->>'subject_hash', (a->>'now')::bigint, (a->>'now')::bigint);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_set_customer(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  update flowship.accounts set stripe_customer = a->>'customer', updated_at = (a->>'now')::bigint where id = a->>'id';
  return to_jsonb(found);
end $$;
create or replace function flowship.op_set_subscription(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  update flowship.accounts set
    subscription_id = a->>'subscription_id',
    subscription_status = a->>'status',
    premium = case when coalesce((a->>'premium')::boolean, false) then 1 else 0 end,
    past_due_since = (a->>'past_due_since')::bigint,
    updated_at = (a->>'now')::bigint
  where id = a->>'id';
  return to_jsonb(found);
end $$;
-- Grants: Premium given by the owner without a payment, by account number.
create or replace function flowship.op_grant_for(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select to_jsonb(g) from flowship.grants g where g.account_id = a->>'account_id'
$$;
create or replace function flowship.op_put_grant(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'account_id' is null or a->>'now' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.grants (account_id, note, created_at) values (a->>'account_id', a->>'note', (a->>'now')::bigint)
    on conflict (account_id) do update set note = excluded.note, created_at = excluded.created_at;
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_remove_grant(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  delete from flowship.grants where account_id = a->>'account_id';
  return to_jsonb(found);
end $$;
create or replace function flowship.op_all_grants(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select coalesce(jsonb_agg(to_jsonb(g) order by g.created_at, g.account_id), '[]'::jsonb) from flowship.grants g
$$;

-- Sessions
create or replace function flowship.op_insert_session(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'token_hash' is null or a->>'account_id' is null or a->>'kind' is null or a->>'now' is null or a->>'expires_at' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.sessions (token_hash, account_id, kind, created_at, expires_at)
    values (a->>'token_hash', a->>'account_id', a->>'kind', (a->>'now')::bigint, (a->>'expires_at')::bigint);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_session_by_hash(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select to_jsonb(t) from flowship.sessions t where t.token_hash = a->>'token_hash'
$$;
-- One call for a request that carries a session: the session, its account, its
-- grant (or null), and what the account's pacing holds now (the bucket as
-- stored, the sum and the count of running reservations).
create or replace function flowship.op_session_state(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object(
    'session', to_jsonb(s),
    'account', (select to_jsonb(t) from flowship.accounts t where t.id = s.account_id),
    'grant', (select to_jsonb(g) from flowship.grants g where g.account_id = s.account_id),
    'bucket', (select jsonb_build_object('level', b.level, 'at', b.at) from flowship.buckets b where b.account_id = s.account_id),
    'reserved', (select coalesce(sum(r.amount), 0) from flowship.reservations r where r.account_id = s.account_id),
    'running', (select count(*) from flowship.reservations r where r.account_id = s.account_id)
  )
  from flowship.sessions s where s.token_hash = a->>'token_hash'
$$;
create or replace function flowship.op_delete_session(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  delete from flowship.sessions where token_hash = a->>'token_hash';
  return to_jsonb(found);
end $$;

-- Sign-in states and app codes: taken once
create or replace function flowship.op_insert_state(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'state_hash' is null or a->>'verifier' is null or a->>'nonce' is null or a->>'client' is null or a->>'expires_at' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.oauth_states (state_hash, verifier, nonce, client, app_port, app_state, app_challenge, expires_at)
    values (a->>'state_hash', a->>'verifier', a->>'nonce', a->>'client', (a->>'app_port')::integer, a->>'app_state', a->>'app_challenge', (a->>'expires_at')::bigint);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_take_state(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  r flowship.oauth_states;
begin
  delete from flowship.oauth_states where state_hash = a->>'state_hash' returning * into r;
  if not found then return null; end if;
  return to_jsonb(r);
end $$;
create or replace function flowship.op_insert_code(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'code_hash' is null or a->>'account_id' is null or a->>'challenge' is null or a->>'expires_at' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.app_codes (code_hash, account_id, challenge, expires_at)
    values (a->>'code_hash', a->>'account_id', a->>'challenge', (a->>'expires_at')::bigint);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_take_code(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  r flowship.app_codes;
begin
  delete from flowship.app_codes where code_hash = a->>'code_hash' returning * into r;
  if not found then return null; end if;
  return to_jsonb(r);
end $$;

-- Webhook events: true when the id is new (and is now recorded)
create or replace function flowship.op_record_event(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  n integer;
begin
  if a->>'id' is null or a->>'type' is null or a->>'now' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.webhook_events (id, type, received_at) values (a->>'id', a->>'type', (a->>'now')::bigint)
    on conflict (id) do nothing;
  get diagnostics n = row_count;
  return to_jsonb(n = 1);
end $$;
create or replace function flowship.op_forget_event(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  delete from flowship.webhook_events where id = a->>'id';
  return to_jsonb(found);
end $$;

-- Pacing: the single steps (as src/db.mjs has them)
create or replace function flowship.op_bucket(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object('level', b.level, 'at', b.at) from flowship.buckets b where b.account_id = a->>'account_id'
$$;
create or replace function flowship.op_set_bucket(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'account_id' is null or a->>'level' is null or a->>'at' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.buckets (account_id, level, at) values (a->>'account_id', (a->>'level')::double precision, (a->>'at')::bigint)
    on conflict (account_id) do update set level = excluded.level, at = excluded.at;
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_add_reservation(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'id' is null or a->>'account_id' is null or a->>'amount' is null or a->>'at' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.reservations (id, account_id, amount, created_at)
    values (a->>'id', a->>'account_id', (a->>'amount')::double precision, (a->>'at')::bigint);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_take_reservation(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  amt double precision;
begin
  delete from flowship.reservations where id = a->>'id' returning amount into amt;
  if not found then return null; end if;
  return to_jsonb(amt);
end $$;
create or replace function flowship.op_reserved_for(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object('amount', coalesce(sum(r.amount), 0), 'n', count(*)) from flowship.reservations r where r.account_id = a->>'account_id'
$$;
create or replace function flowship.op_reservations(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object('id', r.id, 'account_id', r.account_id, 'amount', r.amount, 'created_at', r.created_at) order by r.created_at, r.id), '[]'::jsonb)
  from flowship.reservations r
$$;

-- Pacing: the whole steps, each in one transaction under the account's lock.
-- reserve: charges in full what a stopped instance left running (reservations
-- made before stale_before, when given), then reserves amount when it fits.
-- Returns {ok, id} or {ok: false, wait_ms} or {ok: false, too_large}, each
-- with level, reserved, running (after this step) and recovered (how many
-- were charged). As Pacer.reserve and Pacer.recover in src/bucket.mjs.
create or replace function flowship.op_reserve(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  acc text := a->>'account_id';
  rid text := a->>'id';
  amount double precision := (a->>'amount')::double precision;
  now_ms bigint := (a->>'now')::bigint;
  capacity double precision := (a->>'capacity')::double precision;
  refill double precision := (a->>'refill_per_ms')::double precision;
  stale_before bigint := (a->>'stale_before')::bigint;
  r record;
  b record;
  lvl double precision;
  reserved double precision;
  running bigint;
  need double precision;
  recovered integer := 0;
begin
  if acc is null or rid is null or amount is null or now_ms is null or capacity is null or refill is null or not (amount >= 0) or not (refill > 0) then
    perform flowship.bad_arguments();
  end if;
  perform flowship.lock_bucket(acc);
  if stale_before is not null then
    for r in delete from flowship.reservations x where x.account_id = acc and x.created_at < stale_before returning x.amount loop
      perform flowship.charge(acc, r.amount, now_ms, capacity, refill);
      recovered := recovered + 1;
    end loop;
  end if;
  select x.level, x.at into b from flowship.buckets x where x.account_id = acc;
  if found then lvl := flowship.level_at(b.level, b.at, now_ms, capacity, refill);
  else lvl := capacity;
  end if;
  select coalesce(sum(x.amount), 0), count(*) into reserved, running from flowship.reservations x where x.account_id = acc;
  if amount > capacity then
    return jsonb_build_object('ok', false, 'too_large', true, 'level', lvl, 'reserved', reserved, 'running', running, 'recovered', recovered);
  end if;
  need := least(amount, capacity) - (lvl - reserved);
  if need > 0 then
    return jsonb_build_object('ok', false, 'wait_ms', ceil(need / refill), 'level', lvl, 'reserved', reserved, 'running', running, 'recovered', recovered);
  end if;
  insert into flowship.reservations (id, account_id, amount, created_at) values (rid, acc, amount, now_ms);
  return jsonb_build_object('ok', true, 'id', rid, 'level', lvl, 'reserved', reserved + amount, 'running', running + 1, 'recovered', recovered);
end $$;

-- settle: removes the reservation and charges, together or not at all. actual
-- is the real cost, or null when the usage never arrived (then the whole
-- reservation is charged). With usage (an object with day and the counts) the
-- day's usage is added in the same step. Returns {charged, overage, level},
-- or null when the reservation is gone. As Pacer.settle in src/bucket.mjs.
create or replace function flowship.op_settle(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  acc text := a->>'account_id';
  rid text := a->>'id';
  actual double precision := (a->>'actual')::double precision;
  now_ms bigint := (a->>'now')::bigint;
  capacity double precision := (a->>'capacity')::double precision;
  refill double precision := (a->>'refill_per_ms')::double precision;
  u jsonb := a->'usage';
  reserved double precision;
  cost double precision;
  overage double precision;
  lvl double precision;
begin
  if acc is null or rid is null or now_ms is null or capacity is null or refill is null then perform flowship.bad_arguments(); end if;
  perform flowship.lock_bucket(acc);
  delete from flowship.reservations x where x.id = rid and x.account_id = acc returning x.amount into reserved;
  if not found then return null; end if;
  cost := case when actual is null then reserved else greatest(0, actual) end;
  overage := greatest(0, cost - reserved);
  lvl := flowship.charge(acc, cost, now_ms, capacity, refill);
  if u is not null and jsonb_typeof(u) = 'object' then
    if u->>'day' is null then perform flowship.bad_arguments(); end if;
    perform flowship.add_usage(acc, u);
  end if;
  return jsonb_build_object('charged', cost, 'overage', overage, 'level', lvl);
end $$;

-- Usage
create or replace function flowship.op_add_usage(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'account_id' is null or a->>'day' is null then perform flowship.bad_arguments(); end if;
  perform flowship.add_usage(a->>'account_id', a);
  return 'true'::jsonb;
end $$;
create or replace function flowship.op_usage_for(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select coalesce(jsonb_agg(to_jsonb(t) order by t.day), '[]'::jsonb) from flowship.usage t where t.account_id = a->>'account_id'
$$;
-- Counts for the owner: no account ids, no content.
create or replace function flowship.op_totals(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object(
    'accounts', (select count(distinct t.account_id) from flowship.usage t),
    'requests', (select coalesce(sum(t.requests), 0) from flowship.usage t),
    'costUsd', (select coalesce(sum(t.cost_usd), 0) from flowship.usage t),
    'overageUsd', (select coalesce(sum(t.overage_usd), 0) from flowship.usage t),
    'paced', (select coalesce(sum(t.paced), 0) from flowship.usage t),
    'premiumAccounts', (select count(*) from flowship.accounts t where t.premium = 1),
    'grantedAccounts', (select count(*) from flowship.grants)
  )
$$;

-- A fixed-window limit by key, shared by every instance. True while the key is
-- within max tries in its window. As limiter in src/app.mjs.
create or replace function flowship.op_rate_hit(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  k text := a->>'key';
  mx integer := (a->>'max')::integer;
  win bigint := (a->>'window_ms')::bigint;
  t bigint := (a->>'now')::bigint;
  c integer;
begin
  if k is null or mx is null or win is null or t is null then perform flowship.bad_arguments(); end if;
  insert into flowship.rate_windows as w (key, count, until) values (k, 1, t + win)
    on conflict (key) do update set
      count = case when w.until <= t then 1 else w.count + 1 end,
      until = case when w.until <= t then t + win else w.until end
    returning w.count into c;
  if random() < 0.02 then
    delete from flowship.rate_windows x where x.until <= t;
  end if;
  return to_jsonb(c <= mx);
end $$;

-- A lease: one holder at a time for a key, until it is released or runs out.
create or replace function flowship.op_lease_take(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  k text := a->>'key';
  h text := a->>'holder';
  ttl bigint := (a->>'ttl_ms')::bigint;
  t bigint := (a->>'now')::bigint;
  got text;
begin
  if k is null or h is null or ttl is null or t is null then perform flowship.bad_arguments(); end if;
  insert into flowship.leases as l (key, holder, until) values (k, h, t + ttl)
    on conflict (key) do update set holder = excluded.holder, until = excluded.until
    where l.until <= t or l.holder = excluded.holder
    returning l.holder into got;
  return to_jsonb(got is not null);
end $$;
create or replace function flowship.op_lease_release(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  delete from flowship.leases where key = a->>'key' and holder = a->>'holder';
  return to_jsonb(found);
end $$;

-- The tier a task keeps, so its prompt cache stays warm on every instance.
create or replace function flowship.op_sticky_get(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object('tier', s.tier, 'until', s.until) from flowship.sticky s
  where s.key = a->>'key' and s.until > (a->>'now')::bigint
$$;
create or replace function flowship.op_sticky_set(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'key' is null or a->>'tier' is null or a->>'until' is null then perform flowship.bad_arguments(); end if;
  insert into flowship.sticky (key, tier, until) values (a->>'key', (a->>'tier')::integer, (a->>'until')::bigint)
    on conflict (key) do update set tier = excluded.tier, until = excluded.until;
  return 'true'::jsonb;
end $$;

-- Forgets what has run out.
create or replace function flowship.op_purge(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  t bigint := (a->>'now')::bigint;
begin
  if t is null then perform flowship.bad_arguments(); end if;
  delete from flowship.oauth_states where expires_at < t;
  delete from flowship.app_codes where expires_at < t;
  delete from flowship.sessions where expires_at < t;
  delete from flowship.rate_windows where until <= t;
  delete from flowship.leases where until <= t;
  delete from flowship.sticky where until <= t;
  return 'true'::jsonb;
end $$;

-- For the live test of the remote store only: removes the rows one test run
-- made. The prefix must itself start with "test-" and be long enough to be one
-- run's own, so this can never reach an account's rows.
create or replace function flowship.op_purge_test(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
declare
  p text := a->>'prefix';
  n bigint := 0;
  c bigint;
begin
  if p is null or p !~ '^test-[A-Za-z0-9-]{8,60}$' then perform flowship.bad_arguments(); end if;
  delete from flowship.reservations where account_id like p || '%' or id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.buckets where account_id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.usage where account_id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.grants where account_id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.sessions where account_id like p || '%' or token_hash like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.app_codes where account_id like p || '%' or code_hash like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.oauth_states where state_hash like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.webhook_events where id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.rate_windows where key like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.leases where key like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.sticky where key like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.accounts where id like p || '%'; get diagnostics c = row_count; n := n + c;
  return to_jsonb(n);
end $$;

-- The one door --------------------------------------------------------------

-- The ops each kind of token may run. A leaked service token cannot give
-- grants or read totals; the owner's token cannot make sessions or accounts.
create or replace function flowship.role_ops(r text) returns text[]
language sql immutable set search_path = '' as $$
  select case r
    when 'service' then array['ping','account_by_subject','account_by_id','account_by_customer','insert_account','set_customer','set_subscription',
      'insert_session','session_by_hash','session_state','delete_session','insert_state','take_state','insert_code','take_code',
      'record_event','forget_event','reserve','settle','add_usage','usage_for','rate_hit','lease_take','lease_release','purge','grant_for']
    when 'owner' then array['ping','account_by_id','grant_for','put_grant','remove_grant','all_grants','totals']
    else array[]::text[]
  end
$$;

-- Runs one operation. The caller must send a token in the header
-- x-flowship-token; its SHA-256 must be in flowship.service_tokens, and the op
-- must be one that token's role may run. Otherwise: status 403, and nothing
-- else is said. The function carries no comment, so the database's public
-- listing says nothing about it.
create or replace function public.flowship_rpc(op text, args jsonb default '{}'::jsonb)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  headers text := current_setting('request.headers', true);
  token text;
  token_role text;
  result jsonb;
begin
  if headers is not null and headers <> '' then
    token := headers::jsonb ->> 'x-flowship-token';
  end if;
  if token is not null and length(token) >= 32 then
    select t.role into token_role from flowship.service_tokens t where t.hash = encode(sha256(convert_to(token, 'UTF8')), 'hex');
  end if;
  if token_role is null then
    raise exception 'not allowed' using errcode = 'PT403';
  end if;
  if op is null or op !~ '^[a-z][a-z_]{0,40}$' or to_regprocedure('flowship.op_' || op || '(jsonb)') is null then
    raise exception 'unknown operation' using errcode = 'PT404';
  end if;
  if token_role <> 'test' and not (op = any (flowship.role_ops(token_role))) then
    raise exception 'not allowed' using errcode = 'PT403';
  end if;
  execute format('select flowship.%I($1)', 'op_' || op) into result using coalesce(args, '{}'::jsonb);
  return result;
end $$;

revoke all on function public.flowship_rpc(text, jsonb) from public;
revoke all on function public.flowship_rpc(text, jsonb) from authenticated;
grant execute on function public.flowship_rpc(text, jsonb) to anon;
comment on function public.flowship_rpc(text, jsonb) is null;

comment on schema flowship is 'FlowShip cloud service storage (private). Reached only through public.flowship_rpc.';
