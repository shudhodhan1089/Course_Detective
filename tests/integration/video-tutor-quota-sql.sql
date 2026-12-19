\echo 'Checking video tutor quotas and the shared Free provider hold'
BEGIN;

INSERT INTO auth.users (id) VALUES
    ('00000000-0000-4000-9000-000000000011'),
    ('00000000-0000-4000-9000-000000000012');

DO $$
DECLARE
    learner uuid := '00000000-0000-4000-9000-000000000011';
    other uuid := '00000000-0000-4000-9000-000000000012';
    today date := (clock_timestamp() at time zone 'America/Los_Angeles')::date;
    lease uuid;
    signature text;
BEGIN
    FOREACH signature IN ARRAY ARRAY[
        'public.reserve_video_tutor_request(uuid,integer,integer,integer,integer,integer)',
        'public.finish_video_tutor_request(uuid,uuid,integer)'
    ] LOOP
        PERFORM generation_test.check_result(
            has_function_privilege('service_role', signature, 'EXECUTE')
            AND NOT has_function_privilege('anon', signature, 'EXECUTE')
            AND NOT has_function_privilege('authenticated', signature, 'EXECUTE'),
            'video tutor RPC is service-only: ' || signature
        );
    END LOOP;

    UPDATE public.quota_counters SET video_quota_day = today, video_seconds = 28680;
    SET LOCAL ROLE service_role;
    PERFORM generation_test.expect_error(
        format('SELECT public.reserve_video_tutor_request(%L, 15, 250000, 500, 1000, 121)', learner),
        'VALIDATION_FAILED'
    );
    lease := (public.reserve_video_tutor_request(learner, 15, 250000, 500, 120000, 120)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'last video window fits the duration cap');
    PERFORM public.finish_video_tutor_request(learner, lease, 0);
    PERFORM generation_test.check_result(
        (public.reserve_video_tutor_request(other, 15, 250000, 500, 1000, 1)->>'retryAt')::timestamptz =
            ((today + 1)::timestamp at time zone 'America/Los_Angeles'),
        'video cap applies across learners and pauses until the Pacific-day reset'
    );
    PERFORM generation_test.check_result(
        public.reserve_tutor_request(other, 15, 120100, 500, 101) ? 'retryAt',
        'a released video request still counts toward the shared caption/generation token budget'
    );
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT video_seconds = 28800 AND daily_requests = 1 FROM public.quota_counters),
        'refused requests do not consume daily duration or a provider request'
    );

    UPDATE public.quota_counters SET video_quota_day = today - 1;
    SET LOCAL ROLE service_role;
    lease := (public.reserve_video_tutor_request(learner, 15, 250000, 500, 1000, 5)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'new Pacific day resets only the old duration usage');
    PERFORM public.finish_video_tutor_request(learner, lease, 45);
    PERFORM generation_test.check_result(
        (public.reserve_video_tutor_request(other, 15, 250000, 500, 1000, 5)->>'retryAt')::timestamptz
            > clock_timestamp() + interval '40 seconds',
        'a provider quota pause holds all link-only learners'
    );
    lease := (public.reserve_tutor_request(other, 15, 250000, 500, 100)->>'leaseId')::uuid;
    PERFORM generation_test.check_result(lease IS NOT NULL, 'caption tutoring can use the remaining text quota');
    PERFORM public.finish_tutor_request(other, lease, 0);
    RESET ROLE;
    PERFORM generation_test.check_result(
        (SELECT video_quota_day = today AND video_seconds = 5 AND daily_requests = 3 FROM public.quota_counters),
        'only admitted video requests charge duration'
    );
END;
$$;

ROLLBACK;
\echo 'Video tutor quota SQL assertions passed.'
