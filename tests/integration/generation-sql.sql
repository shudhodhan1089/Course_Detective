\set QUIET 1

CREATE SCHEMA generation_test;
GRANT USAGE ON SCHEMA generation_test TO anon, authenticated, service_role;

CREATE FUNCTION generation_test.check_result(condition boolean, description text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    IF condition IS DISTINCT FROM TRUE THEN
        RAISE EXCEPTION 'Assertion failed: %', description;
    END IF;
END;
$$;

CREATE FUNCTION generation_test.expect_error(statement text, expected text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE statement;
    EXCEPTION WHEN OTHERS THEN
        IF SQLERRM = expected OR SQLSTATE = expected THEN
            RETURN;
        END IF;
        RAISE EXCEPTION 'Expected %, got % (SQLSTATE %)', expected, SQLERRM, SQLSTATE;
    END;
    RAISE EXCEPTION 'Expected %, but the statement succeeded', expected;
END;
$$;

INSERT INTO auth.users (id) VALUES
    ('00000000-0000-4000-a000-000000000001'),
    ('00000000-0000-4000-a000-000000000002'),
    ('00000000-0000-4000-a000-000000000003');

\echo 'Checking RPC grants and owner isolation'
BEGIN;
DO $$
DECLARE
    entry record;
    routine_count integer := 0;
BEGIN
    FOR entry IN
        SELECT p.oid, p.proname
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
            AND p.proname IN (
                'create_generation_job', 'read_generation_job', 'reserve_generation_step',
                'finish_generation_step', 'cancel_generation_job'
            )
    LOOP
        routine_count := routine_count + 1;
        PERFORM generation_test.check_result(
            has_function_privilege('service_role', entry.oid, 'EXECUTE')
            AND NOT has_function_privilege('anon', entry.oid, 'EXECUTE')
            AND NOT has_function_privilege('authenticated', entry.oid, 'EXECUTE'),
            'RPC is service-only: ' || entry.proname
        );
    END LOOP;
    PERFORM generation_test.check_result(routine_count = 5, 'all five RPCs are present');
    PERFORM generation_test.check_result(
        (SELECT count(*) = 2 AND bool_and(relrowsecurity) FROM pg_class
         WHERE oid IN ('public.profiles'::regclass, 'public.generation_jobs'::regclass)),
        'private tables have row-level security enabled'
    );
END;
$$;

SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner uuid := '00000000-0000-4000-a000-000000000001';
    other uuid := '00000000-0000-4000-a000-000000000002';
    key uuid := '00000000-0000-4000-a000-100000000001';
    input jsonb := '{"videoId":"M7lc1UVf-VE","title":"Example lesson"}';
    first_job jsonb;
    repeated_job jsonb;
    other_job jsonb;
    prior_activity timestamptz := clock_timestamp() - interval '1 day';
BEGIN
    first_job := public.create_generation_job(learner, key, input);
    RESET ROLE;
    UPDATE public.profiles SET last_active_at = prior_activity WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    repeated_job := public.create_generation_job(learner, key, input);
    other_job := public.create_generation_job(other, key, input);
    PERFORM generation_test.check_result(
        first_job->>'id' IS NOT NULL
        AND first_job->>'id' = repeated_job->>'id' AND first_job->>'id' <> other_job->>'id',
        'an identical request replays by owner and key'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.create_generation_job(%L, %L, %L)', learner, key, '{"title":"Different"}'),
        'CONFLICT'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.create_generation_job(%L, %L, %L)', learner, '00000000-0000-4000-a000-100000000002', input),
        'CONFLICT'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.read_generation_job(%L, %L)', other, first_job->>'id'),
        'NOT_FOUND'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.cancel_generation_job(%L, %L)', other, first_job->>'id'),
        'NOT_FOUND'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_generation_step(%L, %L, 2, 1000, 10, 100)', other, first_job->>'id'),
        'NOT_FOUND'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT last_active_at = prior_activity FROM public.profiles WHERE user_id = learner),
        'replays and conflicting requests do not refresh activity'
    );
END;
$$;
RESET ROLE;
SET LOCAL ROLE authenticated;
SELECT set_config('request.jwt.claim.sub', '00000000-0000-4000-a000-000000000002', true) AS fixture_subject \gset
DO $$
BEGIN
    PERFORM generation_test.expect_error(
        'SELECT public.read_generation_job(''00000000-0000-4000-a000-000000000001'',
                                           ''00000000-0000-4000-a000-100000000001'')',
        '42501'
    );
    PERFORM generation_test.expect_error('SELECT * FROM public.generation_jobs', '42501');
END;
$$;
RESET ROLE;
SET LOCAL ROLE anon;
DO $$
BEGIN
    PERFORM generation_test.expect_error('SELECT * FROM public.generation_jobs', '42501');
END;
$$;
ROLLBACK;

\echo 'Checking lease exclusion, cancellation and stale leases'
BEGIN;
SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner uuid := '00000000-0000-4000-a000-000000000001';
    key uuid := '00000000-0000-4000-a000-100000000001';
    job_id uuid;
    reserved jsonb;
    blocked jsonb;
    replacement jsonb;
    cancelled jsonb;
BEGIN
    job_id := (public.create_generation_job(learner, key, '{"title":"Lease exercise"}')->>'id')::uuid;
    reserved := public.reserve_generation_step(learner, job_id, 10, 10000, 20, 100);
    blocked := public.reserve_generation_step(learner, job_id, 10, 10000, 20, 100);
    PERFORM generation_test.check_result(
        reserved->>'leaseId' IS NOT NULL AND blocked->>'leaseId' IS NULL
        AND (blocked->'job'->>'attempts')::integer = 1,
        'a duplicate claim cannot acquire a second lease or add an attempt'
    );

    RESET ROLE;
    UPDATE public.generation_jobs
        SET lease_expires_at = clock_timestamp() - interval '1 second'
        WHERE id = job_id;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_generation_step(%L, %L, %L, %L, %L, NULL)',
            learner, job_id, reserved->>'leaseId', 'ready', '{"lesson":"Stale result"}'),
        'CONFLICT'
    );

    replacement := public.reserve_generation_step(learner, job_id, 10, 10000, 20, 100);
    PERFORM generation_test.check_result(
        replacement->>'leaseId' <> reserved->>'leaseId'
        AND (replacement->'job'->>'attempts')::integer = 2,
        'an expired lease is replaced by a different lease'
    );
    cancelled := public.cancel_generation_job(learner, job_id);
    PERFORM generation_test.check_result(cancelled->>'status' = 'cancelled', 'cancellation is persisted');
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_generation_step(%L, %L, %L, %L, %L, NULL)',
            learner, job_id, replacement->>'leaseId', 'ready', '{"lesson":"Too late"}'),
        'CONFLICT'
    );
    PERFORM generation_test.check_result(
        public.read_generation_job(learner, job_id)->>'status' = 'cancelled',
        'a late write cannot change the cancelled job'
    );
END;
$$;
ROLLBACK;

\echo 'Checking the global lease limit'
BEGIN;
SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner_a uuid := '00000000-0000-4000-a000-000000000001';
    learner_b uuid := '00000000-0000-4000-a000-000000000002';
    learner_c uuid := '00000000-0000-4000-a000-000000000003';
    key uuid := '00000000-0000-4000-a000-100000000001';
    job_a uuid;
    job_b uuid;
    job_c uuid;
    lease_a uuid;
BEGIN
    job_a := (public.create_generation_job(learner_a, key, '{"title":"A"}')->>'id')::uuid;
    job_b := (public.create_generation_job(learner_b, key, '{"title":"B"}')->>'id')::uuid;
    job_c := (public.create_generation_job(learner_c, key, '{"title":"C"}')->>'id')::uuid;
    lease_a := (public.reserve_generation_step(learner_a, job_a, 10, 10000, 20, 100)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(
        lease_a IS NOT NULL,
        'the first job receives a global lease'
    );
    PERFORM generation_test.check_result(
        public.reserve_generation_step(learner_b, job_b, 10, 10000, 20, 100)->>'leaseId' IS NOT NULL,
        'the second job receives a global lease'
    );
    PERFORM generation_test.check_result(
        public.reserve_generation_step(learner_c, job_c, 10, 10000, 20, 100)->>'leaseId' IS NULL,
        'a third simultaneous lease is excluded'
    );

    RESET ROLE;
    DELETE FROM auth.users WHERE id = learner_a;
    PERFORM generation_test.check_result(
        NOT EXISTS (SELECT FROM public.generation_jobs WHERE id = job_a)
        AND NOT EXISTS (SELECT FROM public.profiles WHERE user_id = learner_a)
        AND EXISTS (SELECT FROM public.generation_quota_events WHERE id = lease_a AND NOT released),
        'identity deletion cascades private rows while the anonymous reservation survives'
    );
    UPDATE public.generation_jobs SET retry_at = clock_timestamp() - interval '1 second' WHERE id = job_c;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.check_result(
        public.reserve_generation_step(learner_c, job_c, 10, 10000, 20, 100)->>'leaseId' IS NULL,
        'deleting an owner cannot free an in-flight global slot'
    );

    RESET ROLE;
    UPDATE public.generation_quota_events SET reserved_at = clock_timestamp() - interval '61 seconds' WHERE id = lease_a;
    UPDATE public.generation_jobs SET retry_at = clock_timestamp() - interval '1 second' WHERE id = job_c;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.check_result(
        public.reserve_generation_step(learner_c, job_c, 10, 10000, 20, 100)->>'leaseId' IS NOT NULL,
        'the anonymous slot can be reused after it expires'
    );
END;
$$;
ROLLBACK;

\echo 'Checking local and provider quota pauses and resume'
BEGIN;
SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner uuid := '00000000-0000-4000-a000-000000000001';
    other uuid := '00000000-0000-4000-a000-000000000002';
    key uuid := '00000000-0000-4000-a000-100000000001';
    job_id uuid;
    other_id uuid;
    first_lease jsonb;
    local_pause jsonb;
    unit_pause jsonb;
    daily_pause jsonb;
    provider_pause jsonb;
    resumed jsonb;
    completed jsonb;
    result jsonb := '{"schemaVersion":1,"lesson":{"title":"Validated lesson"}}';
BEGIN
    job_id := (public.create_generation_job(learner, key, '{"title":"Quota exercise"}')->>'id')::uuid;
    other_id := (public.create_generation_job(other, key, '{"title":"Quota exercise two"}')->>'id')::uuid;
    first_lease := public.reserve_generation_step(learner, job_id, 1, 1000, 20, 100);
    PERFORM generation_test.check_result(first_lease->>'leaseId' IS NOT NULL, 'the remaining free call is reserved');

    local_pause := public.reserve_generation_step(other, other_id, 1, 1000, 20, 100);
    PERFORM generation_test.check_result(
        local_pause->>'leaseId' IS NULL AND local_pause->'job'->>'status' = 'paused_quota'
        AND (local_pause->'job'->>'attempts')::integer = 0
        AND (local_pause->'job'->>'retryAt')::timestamptz > clock_timestamp(),
        'exhausted local quota pauses with a retry time and does not consume an attempt'
    );
    RESET ROLE;
    UPDATE public.generation_jobs SET retry_at = clock_timestamp() - interval '1 second' WHERE id = other_id;
    SET LOCAL ROLE service_role;
    unit_pause := public.reserve_generation_step(other, other_id, 10, 150, 20, 100);
    PERFORM generation_test.check_result(
        unit_pause->>'leaseId' IS NULL AND unit_pause->'job'->>'status' = 'paused_quota',
        'the rolling input-unit budget blocks a call that would exceed it'
    );
    RESET ROLE;
    UPDATE public.generation_jobs SET retry_at = clock_timestamp() - interval '1 second' WHERE id = other_id;
    SET LOCAL ROLE service_role;
    daily_pause := public.reserve_generation_step(other, other_id, 10, 1000, 1, 100);
    PERFORM generation_test.check_result(
        daily_pause->>'leaseId' IS NULL AND daily_pause->'job'->>'status' = 'paused_quota',
        'the daily request budget blocks further calls'
    );

    provider_pause := public.finish_generation_step(
        learner, job_id, (first_lease->>'leaseId')::uuid, 'paused_quota', NULL, 60
    );
    PERFORM generation_test.check_result(
        provider_pause->>'status' = 'paused_quota' AND (provider_pause->>'retryAt')::timestamptz > clock_timestamp(),
        'provider quota exhaustion commits a pause'
    );
    PERFORM generation_test.check_result(
        public.reserve_generation_step(learner, job_id, 1, 1000, 20, 100)->>'leaseId' IS NULL,
        'reserving while paused returns no lease'
    );

    RESET ROLE;
    UPDATE public.generation_jobs
        SET retry_at = clock_timestamp() - interval '1 second'
        WHERE id IN (job_id, other_id);
    UPDATE public.generation_quota_events
        SET reserved_at = clock_timestamp() - interval '61 seconds';
    SET LOCAL ROLE service_role;
    resumed := public.reserve_generation_step(learner, job_id, 1, 1000, 20, 100);
    PERFORM generation_test.check_result(
        resumed->>'leaseId' IS NOT NULL AND (resumed->'job'->>'attempts')::integer = 2,
        'the same paused job resumes after capacity becomes available'
    );
    completed := public.finish_generation_step(
        learner, job_id, (resumed->>'leaseId')::uuid, 'ready', result, NULL
    );
    PERFORM generation_test.check_result(
        completed->>'status' = 'ready' AND completed->'result' = result,
        'the successful resumed step publishes exactly the validated result'
    );
END;
$$;
ROLLBACK;

\echo 'Checking the inactivity boundary and rejection of late writes'
BEGIN;
SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner uuid := '00000000-0000-4000-a000-000000000001';
    key uuid := '00000000-0000-4000-a000-100000000001';
    job_id uuid;
    active_lease jsonb;
    read_result jsonb;
    before_expiry timestamptz := clock_timestamp() - interval '29 days 23 hours';
BEGIN
    job_id := (public.create_generation_job(learner, key, '{"title":"Expiry exercise"}')->>'id')::uuid;
    active_lease := public.reserve_generation_step(learner, job_id, 10, 10000, 20, 100);
    PERFORM generation_test.check_result(active_lease->>'leaseId' IS NOT NULL, 'the job has an active lease');

    RESET ROLE;
    UPDATE public.profiles SET last_active_at = before_expiry WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    read_result := public.read_generation_job(learner, job_id);
    PERFORM generation_test.check_result(read_result->>'id' = job_id::text, 'account is readable at 29 days 23 hours');

    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT last_active_at = before_expiry FROM public.profiles WHERE user_id = learner),
        'reading a generation checkpoint does not extend inactivity'
    );
    UPDATE public.profiles
        SET last_active_at = clock_timestamp() - interval '30 days'
        WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.read_generation_job(%L, %L)', learner, job_id),
        'EXPIRED'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_generation_step(%L, %L, 10, 10000, 20, 100)', learner, job_id),
        'EXPIRED'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_generation_step(%L, %L, %L, %L, %L, NULL)',
            learner, job_id, active_lease->>'leaseId', 'ready', '{"lesson":"Late offline result"}'),
        'EXPIRED'
    );
END;
$$;
ROLLBACK;

\echo 'Checking result storage headroom before provider reservation'
BEGIN;
SET LOCAL ROLE service_role;
DO $$
DECLARE
    learner uuid := '00000000-0000-4000-a000-000000000001';
    key uuid := '00000000-0000-4000-a000-100000000001';
    job_id uuid;
    job jsonb;
BEGIN
    job_id := (public.create_generation_job(learner, key, '{"title":"Storage exercise"}')->>'id')::uuid;
    RESET ROLE;
    -- Terminal rows fill the account below its budget while leaving less room
    -- than the maximum result size. Fixtures are inserted as the test operator.
    INSERT INTO public.generation_jobs (user_id, epoch, idempotency_key, status, input)
    SELECT learner, 1, gen_random_uuid(), 'failed',
        jsonb_build_object('sample', repeat('x', CASE WHEN row_number = 19 THEN 100000 ELSE 260000 END))
    FROM generate_series(1, 19) AS fixture(row_number);
    PERFORM generation_test.check_result(
        (SELECT sum(accounted_bytes) BETWEEN 4737857 AND 5000000
         FROM public.generation_jobs WHERE user_id = learner),
        'the fixture has less than 256 KiB of account headroom'
    );

    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_generation_step(%L, %L, 10, 10000, 20, 100)', learner, job_id),
        'STORAGE_LIMIT'
    );
    job := public.read_generation_job(learner, job_id);
    RESET ROLE;
    PERFORM generation_test.check_result(
        job->>'status' = 'queued' AND (job->>'attempts')::integer = 0
        AND NOT EXISTS (SELECT FROM public.generation_quota_events)
        AND (SELECT daily_requests = 0 FROM public.quota_counters),
        'storage rejection leaves the checkpoint and provider counters intact'
    );
END;
$$;
ROLLBACK;

\echo 'Phase 2 generation SQL assertions passed.'
