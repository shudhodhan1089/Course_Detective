begin;

-- Sync is opt-in for an existing, active account. Cursors are account-local and
-- advance under the profile lock, so a client never jumps over a late commit.
create table public.sync_accounts (
    user_id uuid primary key references public.profiles (user_id) on delete cascade,
    last_cursor bigint not null default 0 check (last_cursor between 0 and 9007199254740991)
);

create table public.sync_records (
    user_id uuid not null references public.sync_accounts (user_id) on delete cascade,
    record_id uuid not null,
    course_id uuid not null,
    lesson_id uuid not null,
    kind text not null check (kind in ('note', 'progress')),
    version bigint not null check (version between 1 and 9007199254740991),
    cursor bigint not null check (cursor between 1 and 9007199254740991),
    removed boolean not null,
    value jsonb,
    conflict_of uuid,
    reset_version bigint not null default 0 check (reset_version between 0 and version),
    accounted_bytes integer generated always as (
        512 + coalesce(octet_length(value::text), 0)
    ) stored,
    primary key (user_id, record_id),
    unique (user_id, cursor),
    check ((value is null) = removed),
    check (kind <> 'progress' or (record_id = lesson_id and conflict_of is null))
);

create table public.sync_receipts (
    user_id uuid not null references public.sync_accounts (user_id) on delete cascade,
    mutation_id uuid not null,
    fingerprint bytea not null check (octet_length(fingerprint) = 32),
    ack jsonb not null check (jsonb_typeof(ack) = 'object'),
    accounted_bytes integer generated always as (512 + octet_length(ack::text)) stored,
    primary key (user_id, mutation_id)
);

alter table public.sync_accounts enable row level security;
alter table public.sync_records enable row level security;
alter table public.sync_receipts enable row level security;
revoke all on public.sync_accounts, public.sync_records, public.sync_receipts
    from public, anon, authenticated, service_role;

-- All private writes share generation's existing project and account caps.
-- Receipt costs, retained tombstones, and concurrent generation are covered.
create or replace function cousredetective_private.check_generation_storage(
    p_user_id uuid, p_additional_bytes integer
)
returns void
language plpgsql
set search_path = ''
as $$
begin
    if pg_catalog.pg_database_size(pg_catalog.current_database())
        + greatest(p_additional_bytes, 0) >= 300000000
       or coalesce((select pg_catalog.sum(j.accounted_bytes)
           from public.generation_jobs j where j.user_id = p_user_id), 0)
         + coalesce((select pg_catalog.sum(r.accounted_bytes)
           from public.sync_records r where r.user_id = p_user_id), 0)
         + coalesce((select pg_catalog.sum(r.accounted_bytes)
           from public.sync_receipts r where r.user_id = p_user_id), 0)
         + (case when exists (select 1 from public.sync_accounts a
                            where a.user_id = p_user_id) then 1024 else 0 end)
         + p_additional_bytes > 5000000 then
        raise exception using message = 'STORAGE_LIMIT';
    end if;
end;
$$;

create function cousredetective_private.check_sync_epoch(p_user_id uuid, p_epoch bigint)
returns void
language plpgsql
set search_path = ''
as $$
declare
    v_profile public.profiles;
begin
    if p_user_id is null or p_epoch is null or p_epoch not between 1 and 9007199254740991 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    v_profile := cousredetective_private.active_profile(p_user_id);
    if v_profile.epoch <> p_epoch then
        raise exception using message = 'EXPIRED';
    end if;
end;
$$;

create function public.enable_sync(p_user_id uuid, p_epoch bigint)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
begin
    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
    if not exists (select 1 from public.sync_accounts a where a.user_id = p_user_id) then
        -- Same lock order as generation: profile, then global storage admission.
        perform 1 from public.quota_counters where singleton for update;
        perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
        perform cousredetective_private.check_generation_storage(p_user_id, 1024);
        insert into public.sync_accounts (user_id) values (p_user_id);
    end if;
    return pg_catalog.jsonb_build_object('epoch', p_epoch, 'enabled', true);
end;
$$;

create function cousredetective_private.apply_sync_mutation(
    p_user_id uuid, p_mutation jsonb
)
returns jsonb
language plpgsql
set search_path = ''
as $$
declare
    v_uuid constant text := '^[[:xdigit:]]{8}(-[[:xdigit:]]{4}){3}-[[:xdigit:]]{12}$';
    v_mutation_id uuid;
    v_course_id uuid;
    v_lesson_id uuid;
    v_record_id uuid;
    v_kind text := p_mutation ->> 'kind';
    v_operation text := p_mutation ->> 'operation';
    v_base bigint;
    v_value jsonb := p_mutation -> 'value';
    v_timestamp jsonb;
    v_fingerprint bytea;
    v_receipt public.sync_receipts;
    v_record public.sync_records;
    v_version bigint;
    v_cursor bigint;
    v_reset_version bigint;
    v_conflict_of uuid;
    v_removed boolean;
    v_changed boolean;
    v_result text := 'applied';
    v_ack jsonb;
begin
    if pg_catalog.jsonb_typeof(p_mutation) is distinct from 'object'
        or p_mutation - array['mutationId', 'courseId', 'lessonId', 'recordId',
                               'kind', 'operation', 'baseVersion', 'value'] <> '{}'::jsonb
        or not coalesce((p_mutation ->> 'mutationId') ~ v_uuid, false)
        or not coalesce((p_mutation ->> 'courseId') ~ v_uuid, false)
        or not coalesce((p_mutation ->> 'lessonId') ~ v_uuid, false)
        or not coalesce((p_mutation ->> 'recordId') ~ v_uuid, false)
        or pg_catalog.jsonb_typeof(p_mutation -> 'baseVersion') is distinct from 'number'
        or not coalesce((p_mutation ->> 'baseVersion') ~ '^(0|[1-9][0-9]{0,15})$', false)
        or v_kind is null or v_kind not in ('note', 'progress')
        or v_operation is null or v_operation not in ('upsert', 'delete', 'reset') then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    v_mutation_id := (p_mutation ->> 'mutationId')::uuid;
    v_course_id := (p_mutation ->> 'courseId')::uuid;
    v_lesson_id := (p_mutation ->> 'lessonId')::uuid;
    v_record_id := (p_mutation ->> 'recordId')::uuid;
    v_base := (p_mutation ->> 'baseVersion')::bigint;

    if v_base > 9007199254740991
        or (v_kind = 'progress' and v_record_id <> v_lesson_id)
        or (v_operation = 'reset' and v_kind <> 'progress')
        or (v_operation <> 'upsert' and p_mutation ? 'value')
        or (v_operation = 'upsert' and pg_catalog.jsonb_typeof(v_value) is distinct from 'object') then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    if v_operation = 'upsert' and v_kind = 'progress' then
        if v_value - 'completed' <> '{}'::jsonb
            or pg_catalog.jsonb_typeof(v_value -> 'completed') is distinct from 'boolean' then
            raise exception using message = 'VALIDATION_FAILED';
        end if;
    elsif v_operation = 'upsert' then
        v_timestamp := v_value -> 'timestampMs';
        if v_value - array['markdown', 'timestampMs'] <> '{}'::jsonb
            or pg_catalog.jsonb_typeof(v_value -> 'markdown') is distinct from 'string'
            or pg_catalog.octet_length(v_value ->> 'markdown') > 32768
            or pg_catalog.translate(v_value ->> 'markdown', E'\t\n\r', '')
                ~ U&'[\0001-\001F\007F-\009F]'
            or v_timestamp is null
            or (v_timestamp <> 'null'::jsonb and (
                pg_catalog.jsonb_typeof(v_timestamp) <> 'number'
                or v_timestamp::text !~ '^(0|[1-9][0-9]{0,15})$'
                or case when v_timestamp::text ~ '^(0|[1-9][0-9]{0,15})$'
                        then v_timestamp::text::bigint > 9007199254740991 else false end
            )) then
            raise exception using message = 'VALIDATION_FAILED';
        end if;
    end if;

    v_fingerprint := pg_catalog.sha256(pg_catalog.convert_to(p_mutation::text, 'UTF8'));
    select r.* into v_receipt from public.sync_receipts r
    where r.user_id = p_user_id and r.mutation_id = v_mutation_id;
    if found then
        if v_receipt.fingerprint <> v_fingerprint then
            raise exception using message = 'CONFLICT';
        end if;
        return v_receipt.ack;
    end if;

    select r.* into v_record from public.sync_records r
    where r.user_id = p_user_id and r.record_id = v_record_id;
    v_version := coalesce(v_record.version, 0);
    v_reset_version := coalesce(v_record.reset_version, 0);
    v_conflict_of := v_record.conflict_of;
    v_removed := v_operation = 'delete';
    v_changed := true;

    if v_base > v_version or
        (v_version > 0 and (v_record.course_id <> v_course_id
         or v_record.lesson_id <> v_lesson_id or v_record.kind <> v_kind)) then
        raise exception using message = 'CONFLICT';
    elsif v_record.removed then
        -- A removed ID is never reused. Restore creates a new record ID.
        v_changed := false;
        v_result := 'tombstoned';
    elsif v_operation = 'reset' then
        if v_base <> v_version then
            raise exception using message = 'CONFLICT';
        end if;
        v_value := '{"completed":false}'::jsonb;
        v_reset_version := v_version + 1;
    elsif v_operation = 'upsert' and v_kind = 'progress' and v_version > 0 then
        -- Ordinary writes merge completion monotonically. A stale write from
        -- before an explicit reset cannot restore previous completion.
        v_value := case when v_base < v_reset_version
                             or v_record.value -> 'completed' = 'true'::jsonb
                        then v_record.value else v_value end;
        v_changed := v_value <> v_record.value;
    elsif v_operation = 'upsert' and v_kind = 'note' and v_version > 0 then
        v_changed := v_value <> v_record.value;
        if v_changed and v_base < v_version then
            v_conflict_of := v_record_id;
            v_record_id := pg_catalog.gen_random_uuid();
            v_version := 0;
            v_record := null;
            v_result := 'conflict_copy';
        end if;
    end if;

    if v_changed then
        v_version := v_version + 1;
        update public.sync_accounts
        set last_cursor = last_cursor + 1 where user_id = p_user_id
        returning last_cursor into v_cursor;
    elsif v_result = 'applied' then
        v_result := 'unchanged';
    end if;

    v_ack := pg_catalog.jsonb_build_object(
        'mutationId', v_mutation_id, 'recordId', v_record_id,
        'version', v_version, 'status', v_result
    );
    perform cousredetective_private.check_generation_storage(
        p_user_id, 512 + pg_catalog.octet_length(v_ack::text)
          + case when v_changed then 512 + coalesce(pg_catalog.octet_length(v_value::text), 0)
            - coalesce(v_record.accounted_bytes, 0) else 0 end
    );

    if v_changed then
        insert into public.sync_records as current_record (
            user_id, record_id, course_id, lesson_id, kind, version, cursor,
            removed, value, conflict_of, reset_version
        ) values (
            p_user_id, v_record_id, v_course_id, v_lesson_id, v_kind, v_version,
            v_cursor, v_removed, v_value, v_conflict_of, v_reset_version
        ) on conflict (user_id, record_id) do update set
            version = excluded.version, cursor = excluded.cursor, removed = excluded.removed,
            value = excluded.value, reset_version = excluded.reset_version
        where current_record.version = v_version - 1;
        if not found then
            raise exception using message = 'CONFLICT';
        end if;
    end if;

    insert into public.sync_receipts (user_id, mutation_id, fingerprint, ack)
    values (p_user_id, v_mutation_id, v_fingerprint, v_ack);
    return v_ack;
end;
$$;

create function public.push_sync(p_user_id uuid, p_epoch bigint, p_mutations jsonb)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_mutation jsonb;
    v_acks jsonb := '[]'::jsonb;
begin
    if pg_catalog.jsonb_typeof(p_mutations) is distinct from 'array'
        or pg_catalog.octet_length(p_mutations::text) > 131072 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    if pg_catalog.jsonb_array_length(p_mutations) not between 1 and 20 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;

    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
    if not exists (select 1 from public.sync_accounts a where a.user_id = p_user_id) then
        raise exception using message = 'CONFLICT';
    end if;
    perform 1 from public.quota_counters where singleton for update;
    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);

    for v_mutation in select entry from pg_catalog.jsonb_array_elements(p_mutations) as batch(entry) loop
        v_acks := v_acks || pg_catalog.jsonb_build_array(
            cousredetective_private.apply_sync_mutation(p_user_id, v_mutation));
    end loop;

    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
    return pg_catalog.jsonb_build_object('epoch', p_epoch, 'acks', v_acks);
end;
$$;

create function public.pull_sync(
    p_user_id uuid, p_epoch bigint, p_cursor bigint, p_limit integer default 25
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_current_cursor bigint;
    v_next_cursor bigint;
    v_records jsonb;
begin
    if p_cursor is null or p_cursor not between 0 and 9007199254740991
        or p_limit is null or p_limit not between 1 and 50 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
    select a.last_cursor into v_current_cursor from public.sync_accounts a
    where a.user_id = p_user_id;
    if not found or p_cursor > v_current_cursor then
        raise exception using message = 'CONFLICT';
    end if;

    select coalesce(pg_catalog.max(page.cursor), p_cursor),
        coalesce(pg_catalog.jsonb_agg(pg_catalog.jsonb_build_object(
            'recordId', page.record_id, 'courseId', page.course_id, 'lessonId', page.lesson_id,
            'kind', page.kind, 'version', page.version, 'cursor', page.cursor, 'deleted', page.removed,
            'value', page.value, 'conflictOf', page.conflict_of, 'resetVersion', page.reset_version
        ) order by page.cursor), '[]'::jsonb)
    into v_next_cursor, v_records
    from (
        select candidate.*
        from (
            select r.*, pg_catalog.sum(r.accounted_bytes + 128)
                over (order by r.cursor) as page_bytes
            from public.sync_records r where r.user_id = p_user_id and r.cursor > p_cursor
            order by r.cursor limit p_limit
        ) candidate
        where candidate.page_bytes <= 262144
    ) page;

    perform cousredetective_private.check_sync_epoch(p_user_id, p_epoch);
    return pg_catalog.jsonb_build_object(
        'epoch', p_epoch, 'nextCursor', v_next_cursor,
        'hasMore', v_next_cursor < v_current_cursor, 'records', v_records
    );
end;
$$;

revoke all on function cousredetective_private.check_sync_epoch(uuid, bigint),
    cousredetective_private.apply_sync_mutation(uuid, jsonb)
    from public, anon, authenticated, service_role;
revoke all on function public.enable_sync(uuid, bigint), public.push_sync(uuid, bigint, jsonb),
    public.pull_sync(uuid, bigint, bigint, integer) from public, anon, authenticated, service_role;
grant execute on function public.enable_sync(uuid, bigint),
    public.push_sync(uuid, bigint, jsonb), public.pull_sync(uuid, bigint, bigint, integer)
    to service_role;

commit;
