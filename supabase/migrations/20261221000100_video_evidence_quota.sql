begin;

-- Keep one private lease per learner and separate daily counters for Tutor
-- and chapter video evidence. Existing reservations and counters stay valid.
alter table public.tutor_quota
    drop constraint tutor_quota_daily_requests_check,
    add check (daily_requests between 0 and 10),
    add column daily_video_evidence_requests integer not null default 0
        check (daily_video_evidence_requests between 0 and 90);

create function cousredetective_private.reserve_tutor_or_evidence_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer,
    p_input_units integer, p_video_seconds integer, p_video_evidence boolean
)
returns jsonb
language plpgsql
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
    v_evidence_requests integer;
    v_video_seconds integer;
    v_minute_requests bigint;
    v_minute_input bigint;
    v_live_leases bigint;
    v_retry_at timestamptz;
    v_lease_id uuid;
begin
    if p_user_id is null or p_rpm is null or p_tpm is null or p_rpd is null
       or p_input_units is null or least(p_rpm, p_tpm, p_rpd, p_input_units) <= 0
       or p_input_units > p_tpm or p_video_evidence is null
       or (p_video_evidence and p_video_seconds is null)
       or p_video_seconds not between 1 and 120 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    -- Keep the profile → shared quota lock order used by generation and finish.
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
    v_evidence_requests := case when v_tutor.quota_day = v_day then v_tutor.daily_video_evidence_requests else 0 end;
    v_video_seconds := case when v_counter.video_quota_day = v_day then v_counter.video_seconds else 0 end;

    if v_daily_requests >= p_rpd
       or (p_video_evidence and v_evidence_requests >= 90)
       or (not p_video_evidence and v_tutor_requests >= 10)
       or (p_video_seconds is not null and v_video_seconds + p_video_seconds > 28800) then
        v_retry_at := v_day_reset;
    end if;
    if v_tutor.retry_at > v_now or v_tutor.lease_expires_at > v_now then
        v_retry_at := greatest(v_retry_at, v_tutor.retry_at, v_tutor.lease_expires_at);
    end if;
    if p_video_seconds is not null and v_counter.video_retry_at > v_now then
        v_retry_at := greatest(v_retry_at, v_counter.video_retry_at);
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
    update public.quota_counters
    set quota_day = v_day,
        daily_requests = v_daily_requests + 1,
        video_quota_day = case when p_video_seconds is not null then v_day else video_quota_day end,
        video_seconds = case when p_video_seconds is not null then v_video_seconds + p_video_seconds else video_seconds end
    where singleton;
    insert into public.generation_quota_events (id, reserved_at, input_units)
    values (v_lease_id, v_now, p_input_units);
    insert into public.tutor_quota (
        user_id, quota_day, daily_requests, daily_video_evidence_requests, epoch, lease_id, lease_expires_at
    ) values (
        p_user_id, v_day, v_tutor_requests + (not p_video_evidence)::integer,
        v_evidence_requests + p_video_evidence::integer, v_profile.epoch, v_lease_id,
        v_now + interval '60 seconds'
    ) on conflict (user_id) do update
    set quota_day = excluded.quota_day, daily_requests = excluded.daily_requests,
        daily_video_evidence_requests = excluded.daily_video_evidence_requests,
        epoch = excluded.epoch, lease_id = excluded.lease_id,
        lease_expires_at = excluded.lease_expires_at, retry_at = null;
    if (public.account_activity(p_user_id, true)->>'status') is distinct from 'active' then
        raise exception using message = 'EXPIRED';
    end if;

    return pg_catalog.jsonb_build_object('leaseId', v_lease_id);
end;
$$;

revoke all on function cousredetective_private.reserve_tutor_or_evidence_request(
    uuid, integer, integer, integer, integer, integer, boolean
) from public, anon, authenticated, service_role;

create or replace function public.reserve_tutor_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer, p_input_units integer
)
returns jsonb
language sql
security definer
set search_path = ''
as $$
    select cousredetective_private.reserve_tutor_or_evidence_request(
        p_user_id, p_rpm, p_tpm, p_rpd, p_input_units, null, false
    );
$$;

create or replace function public.reserve_video_tutor_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer,
    p_input_units integer, p_video_seconds integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
begin
    if p_video_seconds is null then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    return cousredetective_private.reserve_tutor_or_evidence_request(
        p_user_id, p_rpm, p_tpm, p_rpd, p_input_units, p_video_seconds, false
    );
end;
$$;

create function public.reserve_video_evidence_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer,
    p_input_units integer, p_video_seconds integer
)
returns jsonb
language sql
security definer
set search_path = ''
as $$
    select cousredetective_private.reserve_tutor_or_evidence_request(
        p_user_id, p_rpm, p_tpm, p_rpd, p_input_units, p_video_seconds, true
    );
$$;

revoke all on function public.reserve_video_evidence_request(
    uuid, integer, integer, integer, integer, integer
) from public, anon, authenticated, service_role;
grant execute on function public.reserve_video_evidence_request(
    uuid, integer, integer, integer, integer, integer
) to service_role;

commit;
