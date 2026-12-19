\echo Checking optional sync, scoped receipts, conflict copies, and account retention
BEGIN;

insert into auth.users (id) values
    ('68000000-0000-0000-0000-000000000001'),
    ('68000000-0000-0000-0000-000000000002');
insert into public.profiles (user_id)
select id from auth.users where id in (
    '68000000-0000-0000-0000-000000000001', '68000000-0000-0000-0000-000000000002'
);

do $$
declare
    a constant uuid := '68000000-0000-0000-0000-000000000001';
    b constant uuid := '68000000-0000-0000-0000-000000000002';
    note_id constant uuid := '68000000-0000-0000-0000-000000000003';
    lesson_id constant uuid := '68000000-0000-0000-0000-000000000004';
    course_id constant uuid := '68000000-0000-0000-0000-000000000005';
    note jsonb;
    progress jsonb;
    outcome jsonb;
    page jsonb;
    second_page jsonb;
    conflicting jsonb;
    conflict_id uuid;
    old_access timestamptz;
begin
    if has_function_privilege('anon', 'public.enable_sync(uuid,bigint)', 'EXECUTE')
       or has_function_privilege('authenticated', 'public.push_sync(uuid,bigint,jsonb)', 'EXECUTE')
       or has_function_privilege('authenticated', 'public.pull_sync(uuid,bigint,bigint,integer)', 'EXECUTE')
       or has_function_privilege('service_role', 'cousredetective_private.apply_sync_mutation(uuid,jsonb)', 'EXECUTE')
       or has_table_privilege('service_role', 'public.sync_records', 'SELECT')
       or not has_function_privilege('service_role', 'public.push_sync(uuid,bigint,jsonb)', 'EXECUTE') then
        raise exception 'sync access grants are too broad or missing';
    end if;

    note := jsonb_build_object(
        'kind', 'note', 'recordId', note_id, 'lessonId', lesson_id, 'courseId', course_id,
        'mutationId', gen_random_uuid(), 'operation', 'upsert', 'baseVersion', 0,
        'value', jsonb_build_object('markdown', '# Example', 'timestampMs', 15000)
    );
    progress := jsonb_build_object(
        'kind', 'progress', 'recordId', lesson_id, 'lessonId', lesson_id, 'courseId', course_id,
        'mutationId', gen_random_uuid(), 'operation', 'upsert', 'baseVersion', 0,
        'value', jsonb_build_object('completed', true)
    );
    begin
        perform public.push_sync(a, 1, jsonb_build_array(note));
        raise exception 'sync worked before opt-in';
    exception when raise_exception then
        if SQLERRM <> 'CONFLICT' then raise; end if;
    end;

    select last_active_at into old_access from public.profiles where user_id = a;
    perform public.enable_sync(a, 1);
    perform public.enable_sync(b, 1);
    outcome := public.push_sync(a, 1, jsonb_build_array(note, progress));
    if outcome -> 'acks' -> 0 ->> 'status' <> 'applied'
       or (outcome -> 'acks' -> 1 ->> 'version')::integer <> 1
       or outcome <> public.push_sync(a, 1, jsonb_build_array(note, progress)) then
        raise exception 'atomic sync ack or retry result is incorrect';
    end if;
    begin
        perform public.push_sync(a, 1, jsonb_build_array(note || '{"value":{"markdown":"Changed","timestampMs":null}}'));
        raise exception 'reused mutation ID changed prior content';
    exception when raise_exception then
        if SQLERRM <> 'CONFLICT' then raise; end if;
    end;

    -- B can use the same client-generated UUIDs, but all deltas and versions
    -- remain scoped to the identity verified by the Edge endpoint.
    outcome := public.pull_sync(b, 1, 0, 10);
    if outcome -> 'records' <> '[]'::jsonb then raise exception 'cross-owner read'; end if;
    perform public.push_sync(b, 1, jsonb_build_array(note));
    page := public.pull_sync(a, 1, 0, 1);
    second_page := public.pull_sync(a, 1, (page ->> 'nextCursor')::bigint, 1);
    if page -> 'hasMore' <> 'true'::jsonb or page ->> 'nextCursor' <> '1'
       or second_page -> 'hasMore' <> 'false'::jsonb or second_page ->> 'nextCursor' <> '2' then
        raise exception 'paginated cursor did not resume at the committed boundary';
    end if;

    -- A stale false is monotonic. An explicit reset changes the record and
    -- prevents any previously queued true from restoring completion.
    outcome := public.push_sync(a, 1, jsonb_build_array(progress ||
        jsonb_build_object('mutationId', gen_random_uuid(), 'value', '{"completed":false}'::jsonb)));
    if outcome -> 'acks' -> 0 ->> 'status' <> 'unchanged' then raise exception 'completion was not monotonic'; end if;
    perform public.push_sync(a, 1, jsonb_build_array((progress - 'value') ||
        jsonb_build_object('mutationId', gen_random_uuid(), 'baseVersion', 1, 'operation', 'reset')));
    outcome := public.push_sync(a, 1, jsonb_build_array(progress || jsonb_build_object('mutationId', gen_random_uuid())));
    if outcome -> 'acks' -> 0 ->> 'status' <> 'unchanged'
       or (public.pull_sync(a, 1, 2, 10) -> 'records' -> 0 -> 'value' -> 'completed') <> 'false'::jsonb then
        raise exception 'pre-reset true overwrote explicit reset';
    end if;

    conflicting := note || jsonb_build_object(
        'mutationId', gen_random_uuid(), 'value', '{"markdown":"Other device","timestampMs":null}'::jsonb);
    outcome := public.push_sync(a, 1, jsonb_build_array(conflicting));
    conflict_id := (outcome -> 'acks' -> 0 ->> 'recordId')::uuid;
    if conflict_id = note_id or outcome -> 'acks' -> 0 ->> 'status' <> 'conflict_copy'
       or outcome <> public.push_sync(a, 1, jsonb_build_array(conflicting)) then
        raise exception 'conflict copy changed on retry';
    end if;
    page := public.pull_sync(a, 1, 3, 10);
    if page -> 'records' -> 0 ->> 'conflictOf' <> note_id::text
       or page -> 'records' -> 0 -> 'value' ->> 'markdown' <> 'Other device' then
        raise exception 'conflict delta lost note content or original scope';
    end if;

    perform public.push_sync(a, 1, jsonb_build_array((note - 'value') ||
        jsonb_build_object('mutationId', gen_random_uuid(), 'operation', 'delete')));
    outcome := public.push_sync(a, 1, jsonb_build_array(conflicting || jsonb_build_object('mutationId', gen_random_uuid())));
    if outcome -> 'acks' -> 0 ->> 'status' <> 'tombstoned'
       or public.pull_sync(a, 1, 4, 10) -> 'records' -> 0 -> 'deleted' <> 'true'::jsonb then
        raise exception 'stale edit revived a deleted note';
    end if;

    -- A rejected second mutation cannot leave the first committed.
    begin
        perform public.push_sync(a, 1, jsonb_build_array(
            progress || jsonb_build_object('mutationId', gen_random_uuid(), 'baseVersion', 2),
            note || jsonb_build_object('mutationId', gen_random_uuid(), 'value', '{"markdown":"bad","timestampMs":-1}'::jsonb)
        ));
        raise exception 'invalid batch was accepted';
    exception when raise_exception then
        if SQLERRM <> 'VALIDATION_FAILED' then raise; end if;
    end;
    page := public.pull_sync(a, 1, 5, 10);
    if page -> 'records' <> '[]'::jsonb then raise exception 'partially applied push'; end if;

    -- Sync accepts the same note text controls as the local editor.
    begin
        perform public.push_sync(a, 1, jsonb_build_array(
            note || jsonb_build_object('mutationId', gen_random_uuid(),
                'value', jsonb_build_object('markdown', U&'bad\0085text', 'timestampMs', null))
        ));
        raise exception 'sync accepted unsupported note control characters';
    exception when raise_exception then
        if SQLERRM <> 'VALIDATION_FAILED' then raise; end if;
    end;
    outcome := public.push_sync(b, 1, jsonb_build_array(note || jsonb_build_object(
        'mutationId', gen_random_uuid(), 'recordId', gen_random_uuid(),
        'value', jsonb_build_object('markdown', E'# Heading\r\n\tItem', 'timestampMs', null)
    )));
    if outcome -> 'acks' -> 0 ->> 'status' <> 'applied' then
        raise exception 'sync rejected valid Markdown whitespace';
    end if;

    -- A synthetic spent receipt budget makes even a no-op reject new receipts,
    -- while an exact previously accepted retry remains safe and available.
    insert into public.sync_receipts (user_id, mutation_id, fingerprint, ack)
    values (a, gen_random_uuid(), sha256('budget'::bytea), jsonb_build_object('padding', repeat('a', 5000000)));
    begin
        perform public.push_sync(a, 1, jsonb_build_array(progress || jsonb_build_object('mutationId', gen_random_uuid())));
        raise exception 'receipts bypassed shared storage cap';
    exception when raise_exception then
        if SQLERRM <> 'STORAGE_LIMIT' then raise; end if;
    end;
    perform public.push_sync(a, 1, jsonb_build_array(note));
    if (select last_active_at from public.profiles where user_id = a) <> old_access then
        raise exception 'background sync renewed account';
    end if;

    begin
        perform public.pull_sync(a, 2, 0, 10);
        raise exception 'incorrect epoch could read';
    exception when raise_exception then
        if SQLERRM <> 'EXPIRED' then raise; end if;
    end;
    update public.profiles set last_active_at = clock_timestamp() - interval '31 days' where user_id = a;
    begin
        perform public.push_sync(a, 1, jsonb_build_array(note));
        raise exception 'expired account could push';
    exception when raise_exception then
        if SQLERRM <> 'EXPIRED' then raise; end if;
    end;
    perform public.run_account_retention(100);
    if exists (select 1 from public.sync_accounts where user_id = a)
       or exists (select 1 from public.sync_records where user_id = a)
       or exists (select 1 from public.sync_receipts where user_id = a)
       or (public.pull_sync(b, 1, 0, 10) -> 'records' -> 0 -> 'value' ->> 'markdown') <> '# Example' then
        raise exception 'account deletion left sync data or damaged another account';
    end if;
end;
$$;

ROLLBACK;
\echo Sync SQL assertions passed.
