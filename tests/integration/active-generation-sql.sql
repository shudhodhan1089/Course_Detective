\echo 'Checking active draft recovery, owner isolation and retention gates'
BEGIN;

INSERT INTO auth.users (id) VALUES
    ('a0000000-0000-4000-a000-000000000001'),
    ('a0000000-0000-4000-a000-000000000002');

DO $$
DECLARE
    owner_id uuid := 'a0000000-0000-4000-a000-000000000001';
    other_id uuid := 'a0000000-0000-4000-a000-000000000002';
    job_key uuid := 'a0000000-0000-4000-a000-000000000003';
    job_id uuid;
    active_job jsonb;
    prior_activity timestamptz := clock_timestamp() - interval '1 day';
BEGIN
    IF has_function_privilege('anon', 'public.read_active_generation_job(uuid)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'public.read_active_generation_job(uuid)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'public.read_active_generation_job(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'Active draft lookup must stay service-only';
    END IF;

    SET LOCAL ROLE service_role;
    IF public.read_active_generation_job(other_id) IS DISTINCT FROM '{"job":null}'::jsonb THEN
        RAISE EXCEPTION 'Unenrolled Auth user should have no active draft';
    END IF;
    job_id := (public.create_generation_job(owner_id, job_key, '{"source":"private caption"}')->>'id')::uuid;
    RESET ROLE;
    UPDATE public.profiles SET last_active_at = prior_activity WHERE user_id = owner_id;
    IF EXISTS (SELECT 1 FROM public.profiles WHERE user_id = other_id) THEN
        RAISE EXCEPTION 'Lookup created the other learner profile';
    END IF;

    SET LOCAL ROLE service_role;
    active_job := public.read_active_generation_job(owner_id)->'job';
    IF active_job IS DISTINCT FROM jsonb_build_object(
        'id', job_id, 'status', 'queued', 'attempts', 0, 'retryAt', null, 'result', null
    ) THEN
        RAISE EXCEPTION 'Lookup must permit only the owner and expose only job status';
    END IF;

    PERFORM public.create_generation_job(other_id, job_key, '{"source":"different caption"}');
    IF public.read_active_generation_job(other_id)->'job'->>'id' IS NOT DISTINCT FROM job_id::text THEN
        RAISE EXCEPTION 'Lookup leaked another learner job';
    END IF;
    BEGIN
        PERFORM public.cancel_generation_job(other_id, job_id);
        RAISE EXCEPTION 'Another learner was able to cancel the active draft';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'NOT_FOUND' THEN RAISE; END IF;
    END;
    PERFORM public.cancel_generation_job(owner_id, job_id);
    IF public.read_active_generation_job(owner_id) IS DISTINCT FROM '{"job":null}'::jsonb THEN
        RAISE EXCEPTION 'Cancelled job is still shown as active';
    END IF;
    RESET ROLE;

    IF (SELECT last_active_at FROM public.profiles WHERE user_id = owner_id) IS DISTINCT FROM prior_activity THEN
        RAISE EXCEPTION 'Checking status renewed the account';
    END IF;
    UPDATE public.profiles
       SET last_active_at = clock_timestamp() - interval '720 hours'
     WHERE user_id = other_id;
    SET LOCAL ROLE service_role;
    BEGIN
        PERFORM public.read_active_generation_job(other_id);
        RAISE EXCEPTION 'Expired learner was able to see the active draft';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'EXPIRED' THEN RAISE; END IF;
    END;
    RESET ROLE;
END;
$$;

ROLLBACK;
\echo 'Active draft recovery SQL assertions passed.'
