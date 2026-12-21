\echo 'Checking scoped, resumable reclamation of locally saved chapter results'
BEGIN;

INSERT INTO auth.users (id) VALUES
    ('00000000-0000-4000-9000-000000000031'),
    ('00000000-0000-4000-9000-000000000032');

DO $$
DECLARE
    learner uuid := '00000000-0000-4000-9000-000000000031';
    other uuid := '00000000-0000-4000-9000-000000000032';
    legacy_key uuid := gen_random_uuid();
    chunk_key uuid := gen_random_uuid();
    legacy_id uuid;
    chunk_id uuid;
    lease uuid;
    payload jsonb := jsonb_build_object('source', repeat('input', 5000));
    output jsonb := jsonb_build_object('lesson', repeat('result', 4000));
    acknowledgement text := 'public.acknowledge_generation_result(uuid,uuid,uuid)';
    creation text := 'public.create_reclaimable_generation_job(uuid,uuid,jsonb)';
BEGIN
    PERFORM generation_test.check_result(
        has_function_privilege('service_role', acknowledgement, 'EXECUTE')
        AND has_function_privilege('service_role', creation, 'EXECUTE')
        AND NOT has_function_privilege('anon', acknowledgement, 'EXECUTE')
        AND NOT has_function_privilege('anon', creation, 'EXECUTE')
        AND NOT has_function_privilege('authenticated', acknowledgement, 'EXECUTE')
        AND NOT has_function_privilege('authenticated', creation, 'EXECUTE'),
        'job creation and acknowledgement are service-only'
    );
    SET LOCAL ROLE service_role;
    legacy_id := (public.create_generation_job(learner, legacy_key, payload)->>'id')::uuid;
    lease := (public.reserve_generation_step(learner, legacy_id, 1000, 1000000, 1000, 1000)->>'leaseId')::uuid;
    PERFORM public.finish_generation_step(learner, legacy_id, lease, 'ready', output, 0);
    PERFORM generation_test.expect_error(
        format('SELECT public.acknowledge_generation_result(%L, %L, %L)', learner, legacy_id, legacy_key),
        'CONFLICT'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.create_reclaimable_generation_job(%L, %L, %L)', learner, legacy_key, payload),
        'CONFLICT'
    );
    PERFORM generation_test.check_result(
        public.read_generation_job(learner, legacy_id)->'result' = output,
        'legacy content cannot be changed to opt in or reclaimed'
    );
    PERFORM public.account_activity(other, true);
    chunk_id := (public.create_reclaimable_generation_job(learner, chunk_key, payload)->>'id')::uuid;
    PERFORM generation_test.expect_error(
        format('SELECT public.acknowledge_generation_result(%L, %L, %L)', learner, chunk_id, chunk_key),
        'CONFLICT'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.acknowledge_generation_result(%L, %L, %L)', other, chunk_id, chunk_key),
        'NOT_FOUND'
    );
    lease := (public.reserve_generation_step(learner, chunk_id, 1000, 1000000, 1000, 1000)->>'leaseId')::uuid;
    PERFORM generation_test.expect_error(
        format('SELECT public.acknowledge_generation_result(%L, %L, %L)', learner, chunk_id, chunk_key),
        'CONFLICT'
    );
    PERFORM public.finish_generation_step(learner, chunk_id, lease, 'ready', output, 0);
    PERFORM generation_test.check_result(
        public.create_reclaimable_generation_job(learner, chunk_key, payload)->'result' = output,
        'a lost response can recover the ready chunk using the same key before acknowledgement'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.acknowledge_generation_result(%L, %L, %L)', learner, chunk_id, legacy_key),
        'CONFLICT'
    );
    PERFORM generation_test.check_result(
        public.acknowledge_generation_result(learner, chunk_id, chunk_key) = '{"acknowledged":true}'::jsonb
        AND public.acknowledge_generation_result(learner, chunk_id, chunk_key) = '{"acknowledged":true}'::jsonb,
        'acknowledgement can be retried after local save'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.read_generation_job(%L, %L)', learner, chunk_id),
        'RESULT_ACKNOWLEDGED'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.create_reclaimable_generation_job(%L, %L, %L)', learner, chunk_key, payload),
        'RESULT_ACKNOWLEDGED'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.create_reclaimable_generation_job(%L, %L, %L)', learner, chunk_key, output),
        'CONFLICT'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_generation_step(%L, %L, 1000, 1000000, 1000, 1000)', learner, chunk_id),
        'RESULT_ACKNOWLEDGED'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT accounted_bytes < 1100 AND result = '{}'::jsonb AND input = '{}'::jsonb
            FROM public.generation_jobs WHERE id = chunk_id)
        AND (SELECT daily_requests = 2 FROM public.quota_counters),
        'the saved marker retains no content and acknowledging does not spend quota'
    );
    SET LOCAL ROLE service_role;
    FOR position IN 2..300 LOOP
        chunk_key := gen_random_uuid();
        chunk_id := (public.create_reclaimable_generation_job(learner, chunk_key, payload)->>'id')::uuid;
        lease := (public.reserve_generation_step(learner, chunk_id, 1000, 1000000, 1000, 1000)->>'leaseId')::uuid;
        PERFORM public.finish_generation_step(learner, chunk_id, lease, 'ready', output, 0);
        PERFORM public.acknowledge_generation_result(learner, chunk_id, chunk_key);
    END LOOP;
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT count(*) = 300 AND sum(accounted_bytes) < 350000
         FROM public.generation_jobs WHERE user_id = learner AND reclaimed_input_digest IS NOT NULL),
        'after a 300-chunk run the acknowledged records fit below the five megabyte limit'
    );
END;
$$;

ROLLBACK;
\echo 'Chunk result acknowledgement SQL assertions passed.'
