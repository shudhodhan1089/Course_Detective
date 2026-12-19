begin;

create function public.read_active_generation_job(p_user_id uuid)
returns jsonb
language plpgsql
security definer
set search_path = ''
set timezone = 'UTC'
as $$
declare
    v_profile public.profiles;
    v_job jsonb;
begin
    -- This status check must neither enroll a new profile nor renew activity.
    v_profile := cousredetective_private.lock_account(p_user_id, false);
    if v_profile.user_id is null then
        return pg_catalog.jsonb_build_object('job', null);
    end if;
    v_profile := cousredetective_private.active_profile(p_user_id);

    select pg_catalog.jsonb_build_object(
        'id', j.id, 'status', j.status, 'attempts', j.attempts,
        'retryAt', j.retry_at, 'result', null
    ) into v_job
    from public.generation_jobs j
    where j.user_id = p_user_id and j.epoch = v_profile.epoch
      and j.status in ('queued', 'generating', 'paused_quota');
    return pg_catalog.jsonb_build_object('job', v_job);
end;
$$;

revoke all on function public.read_active_generation_job(uuid)
    from public, anon, authenticated, service_role;
grant execute on function public.read_active_generation_job(uuid) to service_role;

commit;
