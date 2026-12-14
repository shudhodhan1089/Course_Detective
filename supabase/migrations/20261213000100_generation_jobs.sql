begin;

create schema cousredetective_private;
revoke all on schema cousredetective_private from public, anon, authenticated, service_role;

create table public.profiles (
    user_id uuid primary key references auth.users (id) on delete cascade,
    last_active_at timestamptz not null default pg_catalog.clock_timestamp(),
    epoch bigint not null default 1 check (epoch > 0)
);

create table public.generation_jobs (
    id uuid primary key default pg_catalog.gen_random_uuid(),
    user_id uuid not null references public.profiles (user_id) on delete cascade,
    epoch bigint not null check (epoch > 0),
    idempotency_key uuid not null,
    status text not null default 'queued'
        check (status in ('queued', 'generating', 'paused_quota', 'ready', 'failed', 'cancelled')),
    attempts smallint not null default 0 check (attempts between 0 and 3),
    input jsonb not null
        check (jsonb_typeof(input) = 'object' and octet_length(input::text) <= 262144),
    result jsonb
        check (result is null or (jsonb_typeof(result) = 'object' and octet_length(result::text) <= 262144)),
    accounted_bytes integer generated always as (
        1024 + octet_length(input::text) + coalesce(octet_length(result::text), 0)
    ) stored,
    retry_at timestamptz,
    lease_id uuid unique,
    lease_expires_at timestamptz,
    created_at timestamptz not null default pg_catalog.clock_timestamp(),
    updated_at timestamptz not null default pg_catalog.clock_timestamp(),
    unique (user_id, idempotency_key),
    check ((lease_id is null) = (lease_expires_at is null)),
    check (status <> 'generating' or lease_id is not null),
    check (status in ('generating', 'cancelled') or lease_id is null),
    check (status <> 'paused_quota' or retry_at is not null),
    check (status <> 'ready' or result is not null)
);

create unique index generation_one_active_job
    on public.generation_jobs (user_id)
    where status in ('queued', 'generating', 'paused_quota');

create index generation_live_leases
    on public.generation_jobs (lease_expires_at)
    where lease_id is not null;

create table public.quota_counters (
    singleton boolean primary key default true check (singleton),
    quota_day date,
    daily_requests integer not null default 0 check (daily_requests >= 0)
);

insert into public.quota_counters default values;

-- Reservations survive cancellation and owner deletion. Keep only the rolling
-- minute here and track the Pacific-day request count on the singleton row.
create table public.generation_quota_events (
    id uuid primary key default pg_catalog.gen_random_uuid(),
    reserved_at timestamptz not null,
    input_units integer not null check (input_units > 0),
    released boolean not null default false
);

create index generation_quota_recent on public.generation_quota_events (reserved_at);

alter table public.profiles enable row level security;
alter table public.generation_jobs enable row level security;
alter table public.quota_counters enable row level security;
alter table public.generation_quota_events enable row level security;

revoke all on public.profiles, public.generation_jobs, public.quota_counters,
    public.generation_quota_events from public, anon, authenticated, service_role;

create function cousredetective_private.active_profile(p_user_id uuid)
returns public.profiles
language plpgsql
set search_path = ''
as $$
declare
    v_profile public.profiles;
begin
    select p.* into v_profile from public.profiles p where p.user_id = p_user_id for update;
    if not found then
        raise exception using message = 'NOT_FOUND';
    end if;
    if v_profile.last_active_at <= pg_catalog.clock_timestamp() - interval '720 hours' then
        raise exception using message = 'EXPIRED';
    end if;
    return v_profile;
end;
$$;

create function cousredetective_private.owned_job(p_profile public.profiles, p_job_id uuid)
returns public.generation_jobs
language plpgsql
set search_path = ''
as $$
declare
    v_job public.generation_jobs;
begin
    select j.* into v_job from public.generation_jobs j
    where j.id = p_job_id and j.user_id = p_profile.user_id
    for update;
    if not found then
        raise exception using message = 'NOT_FOUND';
    end if;
    if v_job.epoch <> p_profile.epoch then
        raise exception using message = 'EXPIRED';
    end if;
    return v_job;
end;
$$;

create function cousredetective_private.job_json(p_job public.generation_jobs)
returns jsonb
language sql
stable
set search_path = ''
set timezone = 'UTC'
as $$
    select pg_catalog.jsonb_build_object(
        'id', p_job.id,
        'status', p_job.status,
        'input', p_job.input,
        'result', p_job.result,
        'retryAt', p_job.retry_at,
        'attempts', p_job.attempts
    );
$$;

create function cousredetective_private.check_generation_storage(
    p_user_id uuid, p_additional_bytes integer
)
returns void
language plpgsql
set search_path = ''
as $$
begin
    if pg_catalog.pg_database_size(pg_catalog.current_database()) + p_additional_bytes >= 300000000
       or coalesce((
           select pg_catalog.sum(j.accounted_bytes)
           from public.generation_jobs j
           where j.user_id = p_user_id
       ), 0) + p_additional_bytes > 5000000 then
        raise exception using message = 'STORAGE_LIMIT';
    end if;
end;
$$;

create function public.create_generation_job(
    p_user_id uuid, p_idempotency_key uuid, p_input jsonb
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles;
    v_job public.generation_jobs;
begin
    if p_user_id is null or p_idempotency_key is null or p_input is null
       or pg_catalog.jsonb_typeof(p_input) <> 'object'
       or pg_catalog.octet_length(p_input::text) > 262144 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    insert into public.profiles (user_id)
    select u.id from auth.users u where u.id = p_user_id
    on conflict (user_id) do nothing;
    v_profile := cousredetective_private.active_profile(p_user_id);

    select j.* into v_job from public.generation_jobs j
    where j.user_id = p_user_id and j.idempotency_key = p_idempotency_key;
    if found then
        if v_job.epoch <> v_profile.epoch then
            raise exception using message = 'EXPIRED';
        end if;
        if v_job.input <> p_input then
            raise exception using message = 'CONFLICT';
        end if;
        return cousredetective_private.job_json(v_job);
    end if;
    if exists (
        select 1 from public.generation_jobs j
        where j.user_id = p_user_id and j.status in ('queued', 'generating', 'paused_quota')
    ) then
        raise exception using message = 'CONFLICT';
    end if;

    -- Serialize storage admissions and quota reservations independently of
    -- account ownership. Locks always go profile, job (if any), singleton.
    perform 1 from public.quota_counters where singleton for update;
    v_profile := cousredetective_private.active_profile(p_user_id);
    perform cousredetective_private.check_generation_storage(
        p_user_id, 1024 + pg_catalog.octet_length(p_input::text)
    );

    insert into public.generation_jobs (user_id, epoch, idempotency_key, input)
    values (p_user_id, v_profile.epoch, p_idempotency_key, p_input)
    returning * into v_job;
    update public.profiles set last_active_at = pg_catalog.clock_timestamp()
    where user_id = p_user_id;

    return cousredetective_private.job_json(v_job);
end;
$$;

create function public.read_generation_job(p_user_id uuid, p_job_id uuid)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles := cousredetective_private.active_profile(p_user_id);
begin
    return cousredetective_private.job_json(cousredetective_private.owned_job(v_profile, p_job_id));
end;
$$;

create function public.reserve_generation_step(
    p_user_id uuid, p_job_id uuid, p_rpm integer, p_tpm integer, p_rpd integer, p_input_units integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles;
    v_job public.generation_jobs;
    v_counter public.quota_counters;
    v_now timestamptz;
    v_day date;
    v_live_leases integer;
    v_daily_requests integer;
    v_minute_requests bigint;
    v_minute_input bigint;
    v_retry_at timestamptz;
    v_lease_id uuid;
begin
    if least(p_rpm, p_tpm, p_rpd, p_input_units) <= 0
       or p_rpm is null or p_tpm is null or p_rpd is null or p_input_units is null
       or p_input_units > p_tpm then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    v_profile := cousredetective_private.active_profile(p_user_id);
    v_job := cousredetective_private.owned_job(v_profile, p_job_id);
    if v_job.status in ('ready', 'failed', 'cancelled') then
        return pg_catalog.jsonb_build_object('job', cousredetective_private.job_json(v_job));
    end if;

    select q.* into strict v_counter from public.quota_counters q where singleton for update;
    v_now := pg_catalog.clock_timestamp();
    if v_profile.last_active_at <= v_now - interval '720 hours' then
        raise exception using message = 'EXPIRED';
    end if;
    if v_job.lease_expires_at > v_now or v_job.retry_at > v_now then
        return pg_catalog.jsonb_build_object('job', cousredetective_private.job_json(v_job));
    end if;

    if v_job.attempts >= 3 then
        update public.generation_jobs
        set status = 'failed', retry_at = null, lease_id = null, lease_expires_at = null,
            updated_at = v_now
        where id = p_job_id returning * into v_job;
        return pg_catalog.jsonb_build_object('job', cousredetective_private.job_json(v_job));
    end if;

    -- Count live reservations independently of account data. An auth cascade
    -- or cancellation must not give another caller an in-flight provider slot.
    select count(*) into v_live_leases from public.generation_quota_events q
    where not q.released and q.reserved_at > v_now - interval '60 seconds';
    if v_live_leases >= 2 or exists (
        select 1 from public.generation_jobs j
        where j.user_id = p_user_id and j.lease_id is not null and j.lease_expires_at > v_now
    ) then
        -- An already-started call can still consume its slot after cancellation.
        update public.generation_jobs
        set status = 'queued', retry_at = v_now + interval '5 seconds', lease_id = null,
            lease_expires_at = null, updated_at = v_now
        where id = p_job_id returning * into v_job;
        return pg_catalog.jsonb_build_object('job', cousredetective_private.job_json(v_job));
    end if;

    v_day := (v_now at time zone 'America/Los_Angeles')::date;
    v_daily_requests := case when v_counter.quota_day = v_day then v_counter.daily_requests else 0 end;
    delete from public.generation_quota_events where reserved_at <= v_now - interval '1 minute';
    select count(*), coalesce(pg_catalog.sum(q.input_units), 0)
    into v_minute_requests, v_minute_input
    from public.generation_quota_events q;
    if v_daily_requests >= p_rpd then
        v_retry_at := (v_day + 1)::timestamp at time zone 'America/Los_Angeles';
    end if;
    if v_minute_requests >= p_rpm or v_minute_input + p_input_units > p_tpm then
        select greatest(v_retry_at, min(e.retry_at)) into v_retry_at
        from (
            select q.reserved_at + interval '1 minute' as retry_at,
                count(*) over (order by q.reserved_at, q.id) as expired_requests,
                pg_catalog.sum(q.input_units) over (order by q.reserved_at, q.id) as expired_input
            from public.generation_quota_events q
        ) e
        where v_minute_requests - e.expired_requests < p_rpm
          and v_minute_input - e.expired_input + p_input_units <= p_tpm;
    end if;

    if v_retry_at is not null then
        update public.generation_jobs
        set status = 'paused_quota', retry_at = v_retry_at, lease_id = null, lease_expires_at = null,
            updated_at = v_now
        where id = p_job_id returning * into v_job;
        return pg_catalog.jsonb_build_object('job', cousredetective_private.job_json(v_job));
    end if;

    perform cousredetective_private.check_generation_storage(p_user_id, 262144);
    v_lease_id := pg_catalog.gen_random_uuid();
    update public.quota_counters set quota_day = v_day, daily_requests = v_daily_requests + 1
    where singleton;
    insert into public.generation_quota_events (id, reserved_at, input_units)
    values (v_lease_id, v_now, p_input_units);
    update public.generation_jobs
    set status = 'generating', attempts = attempts + 1, retry_at = null,
        lease_id = v_lease_id, lease_expires_at = v_now + interval '60 seconds',
        updated_at = v_now
    where id = p_job_id returning * into v_job;

    return pg_catalog.jsonb_build_object(
        'job', cousredetective_private.job_json(v_job), 'leaseId', v_job.lease_id
    );
end;
$$;

create function public.finish_generation_step(
    p_user_id uuid, p_job_id uuid, p_lease_id uuid, p_status text, p_result jsonb,
    p_retry_after_seconds integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles;
    v_job public.generation_jobs;
    v_now timestamptz;
    v_status text := p_status;
    v_retry_at timestamptz;
begin
    if p_lease_id is null or p_status is null
       or p_status not in ('ready', 'failed', 'queued', 'paused_quota')
       or (p_retry_after_seconds is not null and p_retry_after_seconds not between 0 and 86400)
       or (p_result is not null and (
           pg_catalog.jsonb_typeof(p_result) <> 'object'
           or pg_catalog.octet_length(p_result::text) > 262144
       ))
       or (p_status = 'ready' and p_result is null)
       or (p_status in ('queued', 'paused_quota') and p_result is not null) then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    v_profile := cousredetective_private.active_profile(p_user_id);
    v_job := cousredetective_private.owned_job(v_profile, p_job_id);
    if v_job.status <> 'generating' or v_job.lease_id is distinct from p_lease_id then
        raise exception using message = 'CONFLICT';
    end if;
    if p_result is not null then
        perform 1 from public.quota_counters where singleton for update;
    end if;
    v_now := pg_catalog.clock_timestamp();
    if v_profile.last_active_at <= v_now - interval '720 hours' then
        raise exception using message = 'EXPIRED';
    end if;
    if v_job.lease_expires_at <= v_now then
        raise exception using message = 'CONFLICT';
    end if;
    if p_result is not null then
        perform cousredetective_private.check_generation_storage(
            p_user_id, pg_catalog.octet_length(p_result::text)
        );
    end if;
    if p_status = 'queued' then
        if v_job.attempts >= 3 then
            v_status := 'failed';
        else
            v_retry_at := v_now + pg_catalog.make_interval(secs => coalesce(p_retry_after_seconds, 5));
        end if;
    elsif p_status = 'paused_quota' then
        v_retry_at := v_now + pg_catalog.make_interval(secs => coalesce(p_retry_after_seconds, 60));
    end if;

    update public.generation_jobs
    set status = v_status, result = p_result, retry_at = v_retry_at,
        lease_id = null, lease_expires_at = null, updated_at = v_now
    where id = p_job_id returning * into v_job;
    update public.generation_quota_events set released = true where id = p_lease_id;
    return cousredetective_private.job_json(v_job);
end;
$$;

create function public.cancel_generation_job(p_user_id uuid, p_job_id uuid)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles := cousredetective_private.active_profile(p_user_id);
    v_job public.generation_jobs := cousredetective_private.owned_job(v_profile, p_job_id);
begin
    if v_job.status in ('queued', 'generating', 'paused_quota') then
        update public.generation_jobs
        set status = 'cancelled', retry_at = null, updated_at = pg_catalog.clock_timestamp()
        where id = p_job_id returning * into v_job;
    end if;
    return cousredetective_private.job_json(v_job);
end;
$$;

revoke execute on all functions in schema cousredetective_private
    from public, anon, authenticated, service_role;

revoke all on function public.create_generation_job(uuid, uuid, jsonb),
    public.read_generation_job(uuid, uuid),
    public.reserve_generation_step(uuid, uuid, integer, integer, integer, integer),
    public.finish_generation_step(uuid, uuid, uuid, text, jsonb, integer),
    public.cancel_generation_job(uuid, uuid) from public, anon, authenticated, service_role;

grant execute on function public.create_generation_job(uuid, uuid, jsonb),
    public.read_generation_job(uuid, uuid),
    public.reserve_generation_step(uuid, uuid, integer, integer, integer, integer),
    public.finish_generation_step(uuid, uuid, uuid, text, jsonb, integer),
    public.cancel_generation_job(uuid, uuid) to service_role;

commit;
