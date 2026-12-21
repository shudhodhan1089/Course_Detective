\echo 'Checking long chapter evidence admission and its shared Free limits'
BEGIN;

INSERT INTO auth.users (id) VALUES
    ('00000000-0000-4000-9000-000000000021'),
    ('00000000-0000-4000-9000-000000000022'),
    ('00000000-0000-4000-9000-000000000023');

DO $$
DECLARE
    learner uuid := '00000000-0000-4000-9000-000000000021';
    other uuid := '00000000-0000-4000-9000-000000000022';
    third uuid := '00000000-0000-4000-9000-000000000023';
    today date := (clock_timestamp() at time zone 'America/Los_Angeles')::date;
    next_day timestamptz := (today + 1)::timestamp at time zone 'America/Los_Angeles';
    lease uuid;
    other_lease uuid;
    signature text := 'public.reserve_video_evidence_request(uuid,integer,integer,integer,integer,integer)';
BEGIN
    PERFORM generation_test.check_result(
        has_function_privilege('service_role', signature, 'EXECUTE')
        AND NOT has_function_privilege('anon', signature, 'EXECUTE')
        AND NOT has_function_privilege('authenticated', signature, 'EXECUTE')
        AND NOT has_function_privilege('service_role',
            'cousredetective_private.reserve_tutor_or_evidence_request(uuid,integer,integer,integer,integer,integer,boolean)', 'EXECUTE'),
        'only the server can select the evidence allowance and only through the bounded wrapper'
    );

    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_video_evidence_request(%L, 15, 250000, 500, 1000, NULL)', learner),
        'VALIDATION_FAILED'
    );
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_video_evidence_request(%L, 15, 250000, 500, 1000, 121)', learner),
        'VALIDATION_FAILED'
    );
    lease := (public.reserve_video_evidence_request(learner, 15, 250000, 500, 1000, 120)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'an evidence-only account can start with zero Tutor requests');
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(learner, 15, 250000, 500, 1000) ? 'retryAt',
        'each learner has only one evidence or Tutor lease at a time'
    );
    other_lease := (public.reserve_video_tutor_request(other, 15, 250000, 500, 1000, 5)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(other_lease IS NOT NULL, 'video Tutor can use the second project slot');
    PERFORM generation_test.check_result(
        public.reserve_video_evidence_request(third, 15, 250000, 500, 1000, 120) ? 'retryAt',
        'Tutor and evidence share both concurrent project slots'
    );
    PERFORM public.finish_video_tutor_request(learner, lease, 0);
    PERFORM public.finish_video_tutor_request(other, other_lease, 0);
    PERFORM generation_test.check_result(
        public.reserve_video_evidence_request(third, 2, 250000, 500, 1000, 120) ? 'retryAt'
        AND public.reserve_video_evidence_request(third, 15, 2500, 500, 1000, 120) ? 'retryAt'
        AND (public.reserve_video_evidence_request(third, 15, 250000, 2, 1000, 120)->>'retryAt')::timestamptz = next_day,
        'evidence still honors shared RPM, TPM, and RPD after leases are released'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT daily_requests = 2 AND video_seconds = 125 FROM public.quota_counters)
        AND (SELECT daily_requests = 0 AND daily_video_evidence_requests = 1 FROM public.tutor_quota WHERE user_id = learner),
        'refusals consume no project or learner quota'
    );

    UPDATE public.tutor_quota SET daily_requests = 10, daily_video_evidence_requests = 89 WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.check_result(
        (public.reserve_video_tutor_request(learner, 15, 250000, 500, 1000, 5)->>'retryAt')::timestamptz = next_day,
        'Tutor keeps its ten-request limit even when evidence has room'
    );
    lease := (public.reserve_video_evidence_request(learner, 15, 250000, 500, 1000, 120)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'the ninetieth evidence window fits even when Tutor is exhausted');
    PERFORM public.finish_video_tutor_request(learner, lease, 0);
    PERFORM generation_test.check_result(
        (public.reserve_video_evidence_request(learner, 15, 250000, 500, 1000, 120)->>'retryAt')::timestamptz = next_day,
        'the evidence allowance pauses at 90 until the Pacific reset'
    );
    lease := (public.reserve_video_evidence_request(other, 15, 250000, 500, 1000, 120)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'one learner exhausting their allowance does not exhaust another learner');
    PERFORM public.finish_video_tutor_request(other, lease, 0);
    RESET ROLE;
    UPDATE public.tutor_quota SET daily_requests = 9 WHERE user_id = learner;
    SET LOCAL ROLE service_role;
    lease := (public.reserve_tutor_request(learner, 15, 250000, 500, 1000)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'Tutor can use its remaining allowance when evidence is exhausted');
    PERFORM public.finish_tutor_request(learner, lease, 0);
    RESET ROLE;

    UPDATE public.tutor_quota SET quota_day = today - 1 WHERE user_id = learner;
    UPDATE public.quota_counters SET video_quota_day = today, video_seconds = 28799;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.check_result(
        (public.reserve_video_evidence_request(learner, 15, 250000, 500, 1000, 2)->>'retryAt')::timestamptz = next_day,
        'evidence pauses at the shared eight-hour project cap'
    );
    lease := (public.reserve_video_evidence_request(learner, 15, 250000, 500, 1000, 1)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'the old learner allowance resets the next Pacific day');
    PERFORM public.finish_video_tutor_request(learner, lease, 45);
    RESET ROLE;
    UPDATE public.quota_counters SET video_quota_day = today - 1;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.check_result(
        (public.reserve_video_tutor_request(other, 15, 250000, 500, 1000, 1)->>'retryAt')::timestamptz
            > clock_timestamp() + interval '40 seconds'
        AND (public.reserve_video_evidence_request(other, 15, 250000, 500, 1000, 1)->>'retryAt')::timestamptz
            > clock_timestamp() + interval '40 seconds',
        'provider quota holds evidence and Tutor across learners'
    );
    RESET ROLE;
    UPDATE public.profiles SET last_active_at = clock_timestamp() - interval '31 days' WHERE user_id = other;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_video_evidence_request(%L, 15, 250000, 500, 1000, 1)', other),
        'EXPIRED'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT daily_requests = 0 AND daily_video_evidence_requests = 1 FROM public.tutor_quota WHERE user_id = learner),
        'the new day resets both learner counts before charging evidence'
    );
END;
$$;

ROLLBACK;
\echo 'Video evidence quota SQL assertions passed.'
