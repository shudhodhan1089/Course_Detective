\set QUIET 1
\echo 'Checking account activity, expiry, deletion retries, and authorization'

BEGIN;
CREATE SCHEMA retention_test;
GRANT USAGE ON SCHEMA retention_test TO service_role;

CREATE FUNCTION retention_test.check_result(condition boolean, description text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    IF condition IS DISTINCT FROM TRUE THEN
        RAISE EXCEPTION 'Assertion failed: %', description;
    END IF;
END;
$$;

CREATE FUNCTION retention_test.expect_error(statement text, expected text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE statement;
    EXCEPTION WHEN OTHERS THEN
        IF SQLERRM = expected THEN
            RETURN;
        END IF;
        RAISE EXCEPTION 'Expected %, got %', expected, SQLERRM;
    END;
    RAISE EXCEPTION 'Expected %, but the statement succeeded', expected;
END;
$$;

CREATE TABLE auth.sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE
);
CREATE TABLE retention_test.deletion_dependency (
    user_id uuid PRIMARY KEY REFERENCES auth.users (id) ON DELETE RESTRICT
);

DO $$
DECLARE
    inactive uuid := '00000000-0000-4000-a000-002000000001';
    explicit uuid := '00000000-0000-4000-a000-002000000002';
    active uuid := '00000000-0000-4000-a000-002000000003';
    key uuid := '00000000-0000-4000-a000-002100000001';
    unknown uuid := '00000000-0000-4000-a000-002900000001';
    dormant_at timestamptz := clock_timestamp() - interval '719 hours';
    fixture_time timestamptz;
    result jsonb;
    job_id uuid;
    lease_id uuid;
    routine text;
BEGIN
    FOREACH routine IN ARRAY ARRAY[
        'account_activity(uuid,boolean)',
        'request_account_deletion(uuid)',
        'run_account_retention(integer)'
    ] LOOP
        PERFORM retention_test.check_result(
            has_function_privilege('service_role', 'public.' || routine, 'EXECUTE')
            AND NOT has_function_privilege('anon', 'public.' || routine, 'EXECUTE')
            AND NOT has_function_privilege('authenticated', 'public.' || routine, 'EXECUTE'),
            'service authorization on ' || routine
        );
    END LOOP;

    INSERT INTO auth.users (id) VALUES (inactive), (explicit), (active);
    INSERT INTO auth.sessions (id, user_id) VALUES (gen_random_uuid(), explicit);
    INSERT INTO retention_test.deletion_dependency (user_id) VALUES (explicit);

    SET LOCAL ROLE service_role;
    PERFORM retention_test.expect_error(
        format('SELECT public.account_activity(%L, true)', unknown), 'NOT_FOUND'
    );
    result := public.account_activity(active);
    PERFORM retention_test.check_result(
        result = '{"status":"active","epoch":null,"lastActiveAt":null,"expiresAt":null}',
        'status reads do not enroll new Auth users'
    );
    result := public.account_activity(active, true);
    PERFORM retention_test.check_result(
        result->>'status' = 'active' AND (result->>'epoch')::bigint = 1
        AND (result->>'expiresAt')::timestamptz - (result->>'lastActiveAt')::timestamptz =
            interval '720 hours',
        'foreground activity enrolls an existing Auth identity'
    );
    PERFORM public.account_activity(inactive, true);
    job_id := (public.create_generation_job(explicit, key, '{"source":"private caption"}')->>'id')::uuid;
    lease_id := (
        public.reserve_generation_step(explicit, job_id, 10, 10000, 20, 100)->>'leaseId'
    )::uuid;
    PERFORM retention_test.check_result(lease_id IS NOT NULL, 'the explicit account has an in-flight job');

    RESET ROLE;
    UPDATE public.profiles SET last_active_at = clock_timestamp() - interval '599 hours 59 minutes'
    WHERE user_id = inactive;
    SET LOCAL ROLE service_role;
    PERFORM retention_test.check_result(
        public.account_activity(inactive)->>'status' = 'active',
        'the warning does not appear before day 25'
    );
    RESET ROLE;
    UPDATE public.profiles SET last_active_at = clock_timestamp() - interval '600 hours'
    WHERE user_id = inactive;
    SET LOCAL ROLE service_role;
    PERFORM retention_test.check_result(
        public.account_activity(inactive)->>'status' = 'expiring',
        'the warning begins at day 25'
    );

    RESET ROLE;
    UPDATE public.profiles SET last_active_at = dormant_at WHERE user_id IN (inactive, active);
    SET LOCAL ROLE service_role;
    result := public.account_activity(inactive);
    PERFORM retention_test.check_result(
        result->>'status' = 'expiring' AND (result->>'lastActiveAt')::timestamptz = dormant_at
        AND (result->>'expiresAt')::timestamptz > clock_timestamp(),
        'read at 29 days 23 hours warns and leaves the original activity time'
    );
    PERFORM retention_test.check_result(
        public.run_account_retention(1) = '{"deleted":0,"failed":0}',
        'cleanup leaves accounts below 30 days intact'
    );
    result := public.account_activity(active, true);
    PERFORM retention_test.check_result(
        result->>'status' = 'active' AND (result->>'lastActiveAt')::timestamptz > dormant_at,
        'genuine foreground action renews an unexpired account'
    );

    RESET ROLE;
    fixture_time := clock_timestamp() - interval '720 hours';
    UPDATE public.profiles SET last_active_at = fixture_time WHERE user_id = inactive;
    SET LOCAL ROLE service_role;
    result := public.account_activity(inactive, true);
    PERFORM retention_test.check_result(
        result->>'status' = 'expired' AND (result->>'lastActiveAt')::timestamptz = fixture_time,
        'foreground activity cannot revive an expired identity'
    );
    PERFORM retention_test.expect_error(
        format('SELECT public.create_generation_job(%L,%L,%L)', inactive,key,'{"source":"old"}'),
        'EXPIRED'
    );
    PERFORM retention_test.check_result(
        public.request_account_deletion(explicit) = '{"status":"deletion_pending"}'
        AND public.request_account_deletion(explicit) = '{"status":"deletion_pending"}',
        'explicit deletion requests are idempotent'
    );
    result := public.account_activity(explicit, true);
    PERFORM retention_test.check_result(
        result->>'status' = 'expired' AND (result->>'epoch')::bigint = 2
        AND (result->>'expiresAt')::timestamptz <= clock_timestamp(),
        'explicit deletion rejects new activity and increments the epoch once'
    );
    PERFORM retention_test.expect_error(
        format('SELECT public.read_generation_job(%L,%L)', explicit, job_id), 'EXPIRED'
    );
    PERFORM retention_test.expect_error(
        format('SELECT public.finish_generation_step(%L,%L,%L,%L,%L,null)',
            explicit,job_id,lease_id,'ready','{"source":"late"}'),
        'EXPIRED'
    );
    result := public.run_account_retention(100);
    PERFORM retention_test.check_result(
        result = '{"deleted":1,"failed":1}',
        'an Auth dependency blocks only its own account purge'
    );

    RESET ROLE;
    PERFORM retention_test.check_result(
        EXISTS (SELECT 1 FROM auth.users WHERE id = explicit)
        AND EXISTS (SELECT 1 FROM public.generation_jobs WHERE id = job_id)
        AND EXISTS (SELECT 1 FROM public.profiles WHERE user_id = explicit
            AND epoch = 2 AND deletion_retry_after > clock_timestamp())
        AND NOT EXISTS (SELECT 1 FROM auth.users WHERE id = inactive)
        AND NOT EXISTS (SELECT 1 FROM public.profiles WHERE user_id = inactive)
        AND EXISTS (SELECT 1 FROM auth.users WHERE id = active),
        'the purged account disappears and the failed account is blocked with retry intact'
    );

    SET LOCAL ROLE service_role;
    PERFORM retention_test.check_result(
        public.run_account_retention() = '{"deleted":0,"failed":0}',
        'an immediate retry respects the saved delay'
    );
    RESET ROLE;
    DELETE FROM retention_test.deletion_dependency WHERE user_id = explicit;
    UPDATE public.profiles SET deletion_retry_after = clock_timestamp() WHERE user_id = explicit;

    SET LOCAL ROLE service_role;
    PERFORM retention_test.check_result(
        public.run_account_retention() = '{"deleted":1,"failed":0}',
        'once the dependency is removed the same purge completes'
    );
    PERFORM retention_test.check_result(
        public.run_account_retention() = '{"deleted":0,"failed":0}',
        'a completed purge is safe to run again'
    );
    PERFORM retention_test.expect_error(
        format('SELECT public.account_activity(%L, true)', explicit), 'NOT_FOUND'
    );
    PERFORM retention_test.expect_error(
        format('SELECT public.create_generation_job(%L,%L,%L)', explicit,key,'{"source":"old"}'),
        'NOT_FOUND'
    );
    RESET ROLE;
    PERFORM retention_test.check_result(
        NOT EXISTS (SELECT 1 FROM auth.users WHERE id = explicit)
        AND NOT EXISTS (SELECT 1 FROM auth.sessions WHERE user_id = explicit)
        AND NOT EXISTS (SELECT 1 FROM public.generation_jobs WHERE id = job_id)
        AND NOT EXISTS (SELECT 1 FROM public.profiles WHERE user_id = explicit)
        AND EXISTS (SELECT 1 FROM public.generation_quota_events WHERE id = lease_id),
        'purge removes Auth and private data while retaining the anonymous in-flight quota event'
    );
END;
$$;

ROLLBACK;
\echo 'Account retention SQL assertions passed.'
