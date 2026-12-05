-- FlowShip cloud service: the profile of an account. Run after 001_storage.sql
-- (and 002, when there is one), in the same database, the same way.
--
-- An account gains two columns:
--   handle      the username the person chose (lower case a to z, 0 to 9 and
--               underscore, 3 to 20; the service checks the shape and the
--               reserved words, src/profile.mjs). Unique without regard to case.
--   picture_url the address of their Google profile picture, only an https
--               address on googleusercontent.com (the service drops anything
--               else). The picture itself is never stored.
-- Still no email and no name. Two new ops, set_handle and set_picture, reached
-- through the one door (public.flowship_rpc) like every other op, and given to
-- the service's token only.
-- Safe to run again: every statement is "if not exists" or "create or replace".

alter table flowship.accounts add column if not exists handle text;
alter table flowship.accounts add column if not exists picture_url text;
create unique index if not exists accounts_handle on flowship.accounts (lower(handle));

-- A username another account has is refused by the unique index (SQLSTATE 23505).
create or replace function flowship.op_set_handle(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'id' is null or a->>'now' is null or coalesce(a->>'handle', '') !~ '^[a-z0-9_]{3,20}$' then perform flowship.bad_arguments(); end if;
  update flowship.accounts set handle = a->>'handle', updated_at = (a->>'now')::bigint where id = a->>'id';
  return to_jsonb(found);
end $$;

create or replace function flowship.op_set_picture(a jsonb) returns jsonb
language plpgsql set search_path = '' as $$
begin
  if a->>'id' is null or a->>'now' is null then perform flowship.bad_arguments(); end if;
  if a->>'picture_url' is not null and a->>'picture_url' !~ '^https://([a-z0-9-]+\.)*googleusercontent\.com/' then perform flowship.bad_arguments(); end if;
  update flowship.accounts set picture_url = a->>'picture_url', updated_at = (a->>'now')::bigint where id = a->>'id';
  return to_jsonb(found);
end $$;

-- The ops each kind of token may run: the list of 001_storage.sql, and the two
-- profile ops for the service. This replaces the function of 001 (and of any
-- file before this one): whoever adds ops in a later file copies this list.
create or replace function flowship.role_ops(r text) returns text[]
language sql immutable set search_path = '' as $$
  select case r
    when 'service' then array['ping','account_by_subject','account_by_id','account_by_customer','insert_account','set_customer','set_subscription',
      'insert_session','session_by_hash','session_state','delete_session','insert_state','take_state','insert_code','take_code',
      'record_event','forget_event','reserve','settle','add_usage','usage_for','rate_hit','lease_take','lease_release','purge','grant_for',
      'set_handle','set_picture']
    when 'owner' then array['ping','account_by_id','grant_for','put_grant','remove_grant','all_grants','totals']
    else array[]::text[]
  end
$$;
