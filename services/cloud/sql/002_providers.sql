-- FlowShip cloud service: the spread of Premium between its model providers
-- (OpenRouter, Anthropic, OpenAI). Run after 001_storage.sql, the same way.
--
-- It adds two tables in the private schema and replaces three ops, with no new
-- op and no change to a role:
--   * flowship.provider_costs: what each provider was paid this month, with
--     its fee. A request goes to the provider with the lowest.
--   * flowship.account_providers: the provider an account's last request ran
--     on, and when. The service keeps an account on it for 10 minutes.
--   * op_session_state also answers both (given the month as YYYY-MM).
--   * op_settle records a served request's provider in the same step.
--   * op_purge forgets an account's last provider after a day.
-- Counts only: no prompts, no replies, no names. As src/db.mjs.
-- Until this file is applied the service still works: the old ops ignore the
-- new fields, and every request goes to the provider first in line.
-- Safe to run again: every statement is "if not exists" or "create or replace".

create table if not exists flowship.provider_costs (
  month text not null check (month ~ '^\d{4}-\d{2}$'),
  provider text not null check (provider in ('anthropic', 'openai', 'openrouter')),
  cost_usd double precision not null default 0,
  primary key (month, provider)
);
create table if not exists flowship.account_providers (
  account_id text primary key,
  provider text not null check (provider in ('anthropic', 'openai', 'openrouter')),
  at bigint not null
);
create index if not exists account_providers_at on flowship.account_providers (at);
revoke all on flowship.provider_costs from public, anon, authenticated;
revoke all on flowship.account_providers from public, anon, authenticated;
alter table flowship.provider_costs enable row level security;
alter table flowship.account_providers enable row level security;

-- One call for a request that carries a session: as in 001, and with a month
-- (YYYY-MM) also what each provider cost in it and the account's last provider.
create or replace function flowship.op_session_state(a jsonb) returns jsonb
language sql set search_path = '' as $$
  select jsonb_build_object(
    'session', to_jsonb(s),
    'account', (select to_jsonb(t) from flowship.accounts t where t.id = s.account_id),
    'grant', (select to_jsonb(g) from flowship.grants g where g.account_id = s.account_id),
    'bucket', (select jsonb_build_object('level', b.level, 'at', b.at) from flowship.buckets b where b.account_id = s.account_id),
    'reserved', (select coalesce(sum(r.amount), 0) from flowship.reservations r where r.account_id = s.account_id),
    'running', (select count(*) from flowship.reservations r where r.account_id = s.account_id)
  ) || case when a->>'month' is null then '{}'::jsonb else jsonb_build_object(
    'providerCosts', (select coalesce(jsonb_object_agg(c.provider, c.cost_usd), '{}'::jsonb) from flowship.provider_costs c where c.month = a->>'month'),
    'provider', (select jsonb_build_object('provider', p.provider, 'at', p.at) from flowship.account_providers p where p.account_id = s.account_id)
  ) end
  from flowship.sessions s where s.token_hash = a->>'token_hash'
$$;

-- As in 001, and a served request (usage with a provider) adds its cost to
-- that provider's month and becomes the account's last provider, in the same step.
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
  prov text := a->'usage'->>'provider';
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
    if prov in ('anthropic', 'openai', 'openrouter') and left(u->>'day', 7) ~ '^\d{4}-\d{2}$' then
      -- What the provider is paid, with its fee (provider_cost_usd); the charge itself when it is not given.
      insert into flowship.provider_costs as t (month, provider, cost_usd) values (left(u->>'day', 7), prov, greatest(0, coalesce((u->>'provider_cost_usd')::double precision, cost)))
        on conflict (month, provider) do update set cost_usd = t.cost_usd + excluded.cost_usd;
      insert into flowship.account_providers (account_id, provider, at) values (acc, prov, now_ms)
        on conflict (account_id) do update set provider = excluded.provider, at = excluded.at;
    end if;
  end if;
  return jsonb_build_object('charged', cost, 'overage', overage, 'level', lvl);
end $$;

-- As in 001, and an account's last provider is forgotten after a day.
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
  delete from flowship.account_providers where at < t - 86400000;
  return 'true'::jsonb;
end $$;

-- The live test's rows: as in 001, and the account's last provider.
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
  delete from flowship.account_providers where account_id like p || '%'; get diagnostics c = row_count; n := n + c;
  delete from flowship.accounts where id like p || '%'; get diagnostics c = row_count; n := n + c;
  return to_jsonb(n);
end $$;
