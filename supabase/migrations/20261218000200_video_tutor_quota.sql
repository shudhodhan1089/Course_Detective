begin;

-- Project-wide limits contain no learner or source data. Each attempt is
-- metered at admission because it may reach the provider before a timeout.
alter table public.quota_counters
    add column video_quota_day date,
    add column video_seconds integer not null default 0 check (video_seconds between 0 and 28800),
    add column video_retry_at timestamptz;

create function public.reserve_video_tutor_request(
    p_user_id uuid, p_rpm integer, p_tpm integer, p_rpd integer,
    p_input_units integer, p_video_seconds integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_counter public.quota_counters;
    v_now timestamptz;
    v_day date;
    v_retry_at timestamptz;
    v_reservation jsonb;
begin
    if p_user_id is null or p_video_seconds is null or p_video_seconds not between 1 and 120 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    -- Use the same profile → quota counter order as the existing reservation.
    insert into public.profiles (user_id)
    select u.id from auth.users u where u.id = p_user_id
    on conflict (user_id) do nothing;
    perform cousredetective_private.active_profile(p_user_id);
    select q.* into strict v_counter from public.quota_counters q where singleton for update;

    v_now := pg_catalog.clock_timestamp();
    v_day := (v_now at time zone 'America/Los_Angeles')::date;
    if v_counter.video_quota_day = v_day and v_counter.video_seconds + p_video_seconds > 28800 then
        v_retry_at := (v_day + 1)::timestamp at time zone 'America/Los_Angeles';
    end if;
    if v_counter.video_retry_at > v_now then
        v_retry_at := greatest(v_retry_at, v_counter.video_retry_at);
    end if;
    if v_retry_at is not null then
        return pg_catalog.jsonb_build_object('retryAt', v_retry_at);
    end if;

    v_reservation := public.reserve_tutor_request(p_user_id, p_rpm, p_tpm, p_rpd, p_input_units);
    if v_reservation ? 'leaseId' then
        update public.quota_counters
        set video_quota_day = quota_day,
            video_seconds = (case when video_quota_day = quota_day then video_seconds else 0 end) + p_video_seconds
        where singleton;
    end if;
    return v_reservation;
end;
$$;

create function public.finish_video_tutor_request(
    p_user_id uuid, p_lease_id uuid, p_retry_after_seconds integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
begin
    perform cousredetective_private.active_profile(p_user_id);
    perform 1 from public.quota_counters where singleton for update;
    perform public.finish_tutor_request(p_user_id, p_lease_id, p_retry_after_seconds);

    if p_retry_after_seconds > 0 then
        update public.quota_counters
        set video_retry_at = greatest(video_retry_at,
            pg_catalog.clock_timestamp() + pg_catalog.make_interval(secs => p_retry_after_seconds))
        where singleton;
    end if;
    return 'null'::jsonb;
end;
$$;

revoke all on function public.reserve_video_tutor_request(uuid, integer, integer, integer, integer, integer),
    public.finish_video_tutor_request(uuid, uuid, integer) from public, anon, authenticated, service_role;
grant execute on function public.reserve_video_tutor_request(uuid, integer, integer, integer, integer, integer),
    public.finish_video_tutor_request(uuid, uuid, integer) to service_role;

commit;
