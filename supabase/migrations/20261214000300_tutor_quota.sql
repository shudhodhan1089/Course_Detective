begin;

-- The tutor keeps no questions, captions, or answers. One row per account
-- tracks its daily allowance and guards concurrent tutor requests.
create table public.tutor_quota (
    user_id uuid primary key references public.profiles (user_id) on delete cascade,
    quota_day date not null,
    daily_requests integer not null check (daily_requests between 1 and 10),
    epoch bigint not null check (epoch > 0),
    lease_id uuid,
    lease_expires_at timestamptz,
    retry_at timestamptz,
    check ((lease_id is null) = (lease_expires_at is null))
);

alter table public.tutor_quota enable row level security;
revoke all on public.tutor_quota from public, anon, authenticated, service_role;

create function public.reserve_tutor_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer, p_input_units integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
set timezone = 'UTC'
as $$
declare
    v_profile public.profiles;
    v_counter public.quota_counters;
    v_tutor public.tutor_quota;
    v_now timestamptz;
    v_day date;
    v_day_reset timestamptz;
    v_daily_requests integer;
    v_tutor_requests integer;
    v_minute_requests bigint;
    v_minute_input bigint;
    v_live_leases bigint;
    v_retry_at timestamptz;
    v_lease_id uuid;
begin
    if p_user_id is null or p_rpm is null or p_tpm is null or p_rpd is null
       or p_input_units is null or least(p_rpm, p_tpm, p_rpd, p_input_units) <= 0
       or p_input_units > p_tpm then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    -- Keep the same profile → shared quota lock order as generation.
    insert into public.profiles (user_id)
    select u.id from auth.users u where u.id = p_user_id
    on conflict (user_id) do nothing;
    v_profile := cousredetective_private.active_profile(p_user_id);
    select q.* into strict v_counter from public.quota_counters q where singleton for update;
    v_profile := cousredetective_private.active_profile(p_user_id);
    select q.* into v_tutor from public.tutor_quota q where q.user_id = p_user_id;

    v_now := pg_catalog.clock_timestamp();
    v_day := (v_now at time zone 'America/Los_Angeles')::date;
    v_day_reset := (v_day + 1)::timestamp at time zone 'America/Los_Angeles';
    v_daily_requests := case when v_counter.quota_day = v_day then v_counter.daily_requests else 0 end;
    v_tutor_requests := case when v_tutor.quota_day = v_day then v_tutor.daily_requests else 0 end;
    if v_daily_requests >= p_rpd or v_tutor_requests >= 10 then
        v_retry_at := v_day_reset;
    end if;
    if v_tutor.retry_at > v_now or v_tutor.lease_expires_at > v_now then
        v_retry_at := greatest(v_retry_at, v_tutor.retry_at, v_tutor.lease_expires_at);
    end if;
    if v_retry_at is not null then
        return pg_catalog.jsonb_build_object('retryAt', v_retry_at);
    end if;

    delete from public.generation_quota_events where reserved_at <= v_now - interval '1 minute';
    select count(*), coalesce(pg_catalog.sum(q.input_units), 0),
        count(*) filter (where not q.released)
    into v_minute_requests, v_minute_input, v_live_leases
    from public.generation_quota_events q;
    if v_minute_requests >= p_rpm or v_minute_input + p_input_units > p_tpm then
        return pg_catalog.jsonb_build_object('retryAt', v_now + interval '60 seconds');
    end if;
    if v_live_leases >= 2 then
        return pg_catalog.jsonb_build_object('retryAt', v_now + interval '5 seconds');
    end if;

    perform cousredetective_private.check_generation_storage(p_user_id, 1024);
    v_lease_id := pg_catalog.gen_random_uuid();
    update public.quota_counters set quota_day = v_day, daily_requests = v_daily_requests + 1
    where singleton;
    insert into public.generation_quota_events (id, reserved_at, input_units)
    values (v_lease_id, v_now, p_input_units);
    insert into public.tutor_quota (
        user_id, quota_day, daily_requests, epoch, lease_id, lease_expires_at
    ) values (
        p_user_id, v_day, v_tutor_requests + 1, v_profile.epoch, v_lease_id,
        v_now + interval '60 seconds'
    ) on conflict (user_id) do update
    set quota_day = excluded.quota_day, daily_requests = excluded.daily_requests,
        epoch = excluded.epoch, lease_id = excluded.lease_id,
        lease_expires_at = excluded.lease_expires_at, retry_at = null;
    if (public.account_activity(p_user_id, true)->>'status') is distinct from 'active' then
        raise exception using message = 'EXPIRED';
    end if;

    return pg_catalog.jsonb_build_object('leaseId', v_lease_id);
end;
$$;

create function public.finish_tutor_request(
    p_user_id uuid, p_lease_id uuid, p_retry_after_seconds integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles;
    v_tutor public.tutor_quota;
    v_now timestamptz;
begin
    if p_user_id is null or p_lease_id is null or p_retry_after_seconds is null
       or p_retry_after_seconds not between 0 and 86400 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    v_profile := cousredetective_private.active_profile(p_user_id);
    select q.* into v_tutor from public.tutor_quota q where q.user_id = p_user_id;
    v_now := pg_catalog.clock_timestamp();
    if not found or v_tutor.lease_id is distinct from p_lease_id
       or v_tutor.lease_expires_at <= v_now then
        raise exception using message = 'CONFLICT';
    end if;
    if v_profile.epoch <> v_tutor.epoch
       or v_profile.last_active_at <= v_now - interval '720 hours' then
        raise exception using message = 'EXPIRED';
    end if;
    update public.tutor_quota
    set lease_id = null, lease_expires_at = null,
        retry_at = case when p_retry_after_seconds > 0 then
            v_now + pg_catalog.make_interval(secs => p_retry_after_seconds) end
    where user_id = p_user_id;
    update public.generation_quota_events set released = true where id = p_lease_id;
    return 'null'::jsonb;
end;
$$;

revoke all on function public.reserve_tutor_request(uuid, integer, integer, integer, integer),
    public.finish_tutor_request(uuid, uuid, integer) from public, anon, authenticated, service_role;
grant execute on function public.reserve_tutor_request(uuid, integer, integer, integer, integer),
    public.finish_tutor_request(uuid, uuid, integer) to service_role;

commit;
