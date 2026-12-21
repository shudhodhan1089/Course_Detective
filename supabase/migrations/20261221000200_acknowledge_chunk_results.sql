begin;

-- A ready chunk can shed its caption/evidence payload and draft after the
-- creating device durably stores them. Keep its key and input digest so a
-- repeated create can never trigger another provider call.
alter table public.generation_jobs
    add column reclaim_after_save boolean not null default false,
    add column reclaimed_input_digest bytea,
    add check (
        reclaimed_input_digest is null or
        (reclaim_after_save and status = 'ready' and lease_id is null
            and input = '{}'::jsonb and result is not distinct from '{}'::jsonb
            and pg_catalog.octet_length(reclaimed_input_digest) = 32)
    );

create or replace function cousredetective_private.job_json(p_job public.generation_jobs)
returns jsonb
language plpgsql
stable
set search_path = ''
set timezone = 'UTC'
as $$
begin
    if p_job.reclaimed_input_digest is not null then
        raise exception using message = 'RESULT_ACKNOWLEDGED';
    end if;
    return pg_catalog.jsonb_build_object(
        'id', p_job.id,
        'status', p_job.status,
        'input', p_job.input,
        'result', p_job.result,
        'retryAt', p_job.retry_at,
        'attempts', p_job.attempts
    );
end;
$$;

create function public.create_reclaimable_generation_job(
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
    v_created jsonb;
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
        if not v_job.reclaim_after_save then
            raise exception using message = 'CONFLICT';
        end if;
        if v_job.reclaimed_input_digest is not null then
            if v_job.reclaimed_input_digest <> pg_catalog.sha256(pg_catalog.convert_to(p_input::text, 'UTF8')) then
                raise exception using message = 'CONFLICT';
            end if;
            raise exception using message = 'RESULT_ACKNOWLEDGED';
        end if;
        return public.create_generation_job(p_user_id, p_idempotency_key, p_input);
    end if;

    v_created := public.create_generation_job(p_user_id, p_idempotency_key, p_input);
    update public.generation_jobs set reclaim_after_save = true
    where id = (v_created->>'id')::uuid;
    return v_created;
end;
$$;

create function public.acknowledge_generation_result(
    p_user_id uuid, p_job_id uuid, p_idempotency_key uuid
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
    if p_user_id is null or p_job_id is null or p_idempotency_key is null then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    v_profile := cousredetective_private.active_profile(p_user_id);
    v_job := cousredetective_private.owned_job(v_profile, p_job_id);
    if not v_job.reclaim_after_save or v_job.idempotency_key <> p_idempotency_key
       or v_job.status <> 'ready' then
        raise exception using message = 'CONFLICT';
    end if;
    if v_job.reclaimed_input_digest is null then
        update public.generation_jobs
        set reclaimed_input_digest = pg_catalog.sha256(pg_catalog.convert_to(input::text, 'UTF8')),
            input = '{}'::jsonb, result = '{}'::jsonb, updated_at = pg_catalog.clock_timestamp()
        where id = p_job_id;
    end if;
    return pg_catalog.jsonb_build_object('acknowledged', true);
end;
$$;

revoke all on function public.create_reclaimable_generation_job(uuid, uuid, jsonb),
    public.acknowledge_generation_result(uuid, uuid, uuid)
    from public, anon, authenticated, service_role;
grant execute on function public.create_reclaimable_generation_job(uuid, uuid, jsonb),
    public.acknowledge_generation_result(uuid, uuid, uuid) to service_role;

commit;
