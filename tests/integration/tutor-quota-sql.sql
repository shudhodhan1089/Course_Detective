\echo 'Checking tutor admission, shared provider quota and account expiry'
BEGIN;

INSERT INTO auth.users (id) VALUES
    ('00000000-0000-4000-9000-000000000001'),
    ('00000000-0000-4000-9000-000000000002'),
    ('00000000-0000-4000-9000-000000000003');

DO $$
DECLARE
    learner uuid := '00000000-0000-4000-9000-000000000001';
    other uuid := '00000000-0000-4000-9000-000000000002';
    generation_owner uuid := '00000000-0000-4000-9000-000000000003';
    other_job uuid;
    other_lease uuid;
    tutor_lease uuid;
    quota_reply jsonb;
    entry record;
BEGIN
    FOR entry IN
        SELECT p.oid, p.proname
        FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public' AND p.proname IN ('reserve_tutor_request', 'finish_tutor_request')
    LOOP
        PERFORM generation_test.check_result(
            has_function_privilege('service_role', entry.oid, 'EXECUTE')
            AND NOT has_function_privilege('anon', entry.oid, 'EXECUTE')
            AND NOT has_function_privilege('authenticated', entry.oid, 'EXECUTE'),
            'tutor RPC is service-only: ' || entry.proname
        );
    END LOOP;
    PERFORM generation_test.check_result(
        (SELECT relrowsecurity FROM pg_class WHERE oid = 'public.tutor_quota'::regclass)
        AND NOT has_table_privilege('authenticated', 'public.tutor_quota', 'SELECT'),
        'learner quota details are private'
    );

    SET LOCAL ROLE service_role;
    tutor_lease := (public.reserve_tutor_request(learner, 15, 250000, 500, 100)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(tutor_lease IS NOT NULL, 'first tutor request enrolls an authenticated owner');
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(learner, 15, 250000, 500, 100) ? 'retryAt',
        'a duplicate in-flight request consumes no quota'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_tutor_request(%L, %L, 0)', other, tutor_lease),
        'NOT_FOUND'
    );
    other_job := (public.create_generation_job(generation_owner, gen_random_uuid(), '{}')->>'id')::uuid;
    other_lease := (public.reserve_generation_step(generation_owner, other_job, 15, 250000, 500, 100)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(other_lease IS NOT NULL, 'generation can acquire the second provider slot');
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(other, 15, 250000, 500, 100) ? 'retryAt',
        'both request kinds count toward the two global provider slots'
    );
    PERFORM public.finish_tutor_request(learner, tutor_lease, 45);
    PERFORM generation_test.check_result(
        (public.reserve_tutor_request(learner, 15, 250000, 500, 100)->>'retryAt')::timestamptz
            > clock_timestamp() + interval '40 seconds',
        'provider retry delay holds the learner without consuming another reservation'
    );
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(other, 2, 250000, 500, 100) ? 'retryAt',
        'a released lease still consumes the same shared RPM as generation'
    );
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(other, 15, 299, 500, 100) ? 'retryAt',
        'tutor and generation input units share one TPM budget'
    );
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(other, 15, 250000, 2, 100) ? 'retryAt',
        'tutoring shares the generation Pacific-day RPD budget'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT daily_requests = 2 FROM public.quota_counters)
        AND (SELECT count(*) = 2 FROM public.generation_quota_events),
        'rejected attempts do not charge provider quota'
    );

    UPDATE public.tutor_quota SET retry_at = NULL WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    FOR attempt IN 2..10 LOOP
        tutor_lease := (public.reserve_tutor_request(learner, 15, 250000, 500, 100)->>'leaseId')::uuid;
        PERFORM public.finish_tutor_request(learner, tutor_lease, 0);
    END LOOP;
    quota_reply := public.reserve_tutor_request(learner, 15, 250000, 500, 100);
    PERFORM generation_test.check_result(
        (quota_reply->>'retryAt')::timestamptz =
            (((clock_timestamp() at time zone 'America/Los_Angeles')::date + 1)::timestamp at time zone 'America/Los_Angeles'),
        'a learner has 10 requests per Pacific day'
    );
    tutor_lease := (public.reserve_tutor_request(other, 15, 250000, 500, 100)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(tutor_lease IS NOT NULL, 'learner caps are isolated');
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_tutor_request(%L, %L, 0)', learner, tutor_lease),
        'CONFLICT'
    );
    PERFORM public.request_account_deletion(other);
    PERFORM generation_test.expect_error(
        format('SELECT public.finish_tutor_request(%L, %L, 0)', other, tutor_lease),
        'EXPIRED'
    );
    PERFORM public.run_account_retention();
    RESET ROLE;
    PERFORM generation_test.check_result(
        NOT EXISTS (SELECT FROM public.tutor_quota WHERE user_id = other)
        AND EXISTS (SELECT FROM public.generation_quota_events WHERE id = tutor_lease AND NOT released),
        'account purge removes tutor metadata and preserves the anonymous in-flight quota charge'
    );
END;
$$;

ROLLBACK;
\echo 'Tutor SQL assertions passed.'
