begin;

alter table public.profiles
    add column deletion_requested_at timestamptz,
    add column deletion_retry_after timestamptz,
    add constraint profiles_deletion_retry_pending
        check (deletion_retry_after is null or deletion_requested_at is not null);

create index profiles_last_activity on public.profiles (last_active_at)
    where deletion_requested_at is null;
create index profiles_pending_deletion on public.profiles (deletion_requested_at)
    where deletion_requested_at is not null;

create or replace function cousredetective_private.active_profile(p_user_id uuid)
returns public.profiles
language plpgsql
set search_path = ''
as $$
declare
    v_profile public.profiles;
begin
    select p.* into v_profile from public.profiles p
    where p.user_id = p_user_id for update;
    if not found then
        raise exception using message = 'NOT_FOUND';
    end if;
    if v_profile.deletion_requested_at is not null
       or v_profile.last_active_at <= pg_catalog.clock_timestamp() - interval '720 hours' then
        raise exception using message = 'EXPIRED';
    end if;
    return v_profile;
end;
$$;

-- Only called by the server after validating a permanent Auth identity.
-- A status read never enrolls the account or renews its inactivity deadline.
create function cousredetective_private.lock_account(p_user_id uuid, p_enroll boolean)
returns public.profiles
language plpgsql
set search_path = ''
as $$
declare
    v_profile public.profiles;
begin
    if p_enroll then
        insert into public.profiles (user_id)
        select a.id from auth.users a where a.id = p_user_id
        on conflict (user_id) do nothing;
    end if;
    select p.* into v_profile from public.profiles p
    where p.user_id = p_user_id for update;
    if not found and not exists (select 1 from auth.users a where a.id = p_user_id) then
        raise exception using message = 'NOT_FOUND';
    end if;
    return v_profile;
end;
$$;

create function public.account_activity(p_user_id uuid, p_touch boolean default false)
returns jsonb
language plpgsql
security definer
set search_path = ''
set timezone = 'UTC'
as $$
declare
    v_profile public.profiles;
    v_now timestamptz;
    v_expires timestamptz;
    v_status text := 'active';
begin
    if p_user_id is null or p_touch is null then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    v_profile := cousredetective_private.lock_account(p_user_id, p_touch);
    v_now := pg_catalog.clock_timestamp();
    v_expires := least(v_profile.last_active_at + interval '720 hours', v_profile.deletion_requested_at);
    if v_profile.deletion_requested_at is not null or v_expires <= v_now then
        v_status := 'expired';
    elsif p_touch then
        update public.profiles set last_active_at = v_now where user_id = p_user_id;
        v_profile.last_active_at := v_now;
        v_expires := v_now + interval '720 hours';
    elsif v_profile.last_active_at <= v_now - interval '600 hours' then
        v_status := 'expiring';
    end if;
    return pg_catalog.jsonb_build_object(
        'status', v_status, 'lastActiveAt', v_profile.last_active_at,
        'expiresAt', v_expires, 'epoch', v_profile.epoch
    );
end;
$$;

-- The caller holds the profile row lock. Increment once so completed work
-- from the former epoch cannot publish during a cleanup retry.
create function cousredetective_private.mark_account_deletion(p_user_id uuid)
returns void
language sql
set search_path = ''
as $$
    update public.profiles
    set epoch = epoch + 1, deletion_requested_at = pg_catalog.clock_timestamp()
    where user_id = p_user_id and deletion_requested_at is null;
$$;

create function public.request_account_deletion(p_user_id uuid)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
begin
    if p_user_id is null then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    perform cousredetective_private.lock_account(p_user_id, true);
    perform cousredetective_private.mark_account_deletion(p_user_id);
    return pg_catalog.jsonb_build_object('status', 'deletion_pending');
end;
$$;

-- An operator schedules this bounded worker hourly. No network call or
-- service credential is stored in the scheduler. The project has no Storage
-- objects. A future object store must purge private objects before Auth.
create function public.run_account_retention(p_limit integer default 100)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
    v_profile public.profiles;
    v_scan_at timestamptz;
    v_deleted integer := 0;
    v_failed integer := 0;
begin
    if p_limit is null or p_limit not between 1 and 100 then
        raise exception using message = 'VALIDATION_FAILED';
    end if;
    v_scan_at := pg_catalog.clock_timestamp();
    for v_profile in
        select p.* from public.profiles p
        where (p.deletion_requested_at is not null
                and (p.deletion_retry_after is null or p.deletion_retry_after <= v_scan_at))
           or (p.deletion_requested_at is null and p.last_active_at <= v_scan_at - interval '720 hours')
        order by coalesce(p.deletion_requested_at, p.last_active_at + interval '720 hours'), p.user_id
        limit p_limit for update skip locked
    loop
        perform cousredetective_private.mark_account_deletion(v_profile.user_id);
        begin
            -- Delete private application data, then Auth. Both roll back if
            -- deletion fails. Other service locks see the pending epoch even
            -- after a partial failure. Keep rolling anonymous quota usage.
            delete from public.generation_jobs where user_id = v_profile.user_id;
            delete from auth.users where id = v_profile.user_id;
            v_deleted := v_deleted + 1;
        exception when others then
            update public.profiles set deletion_retry_after =
                pg_catalog.clock_timestamp() + interval '30 minutes'
            where user_id = v_profile.user_id;
            v_failed := v_failed + 1;
        end;
    end loop;
    return pg_catalog.jsonb_build_object('deleted', v_deleted, 'failed', v_failed);
end;
$$;

revoke execute on function cousredetective_private.lock_account(uuid, boolean),
    cousredetective_private.mark_account_deletion(uuid)
    from public, anon, authenticated, service_role;
revoke all on function public.account_activity(uuid, boolean),
    public.request_account_deletion(uuid), public.run_account_retention(integer)
    from public, anon, authenticated, service_role;
grant execute on function public.account_activity(uuid, boolean),
    public.request_account_deletion(uuid), public.run_account_retention(integer)
    to service_role;

commit;
