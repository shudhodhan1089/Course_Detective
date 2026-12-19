#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$repo_root"

for tool in initdb pg_ctl psql; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'Missing PostgreSQL tool: %s. Put PostgreSQL binaries on PATH.\n' "$tool" >&2
        exit 1
    fi
done

# Keep this short enough for the platform's Unix socket path limit.
scratch="$(mktemp -d /tmp/cousre-pg.XXXXXX)"
port=53617

cleanup() {
    local status=$?
    if [[ -f "$scratch/db/postmaster.pid" ]]; then
        if ! env -i PATH="$PATH" LC_ALL=C pg_ctl -D "$scratch/db" -m fast -w stop >/dev/null; then
            printf 'Could not stop the test server. Scratch data was left at %s.\n' "$scratch" >&2
            exit 1
        fi
    fi
    if [[ "$status" -ne 0 && -f "$scratch/server.log" ]]; then
        tail -n 30 "$scratch/server.log" >&2
    fi
    rm -rf -- "$scratch"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Strip inherited libpq and service configuration. Never contact another server.
env -i PATH="$PATH" LC_ALL=C initdb     -D "$scratch/db" --username=fixture_admin --auth=trust --encoding=UTF8 --locale=C --no-instructions     >/dev/null
cat >> "$scratch/db/postgresql.conf" <<CONFIG
listen_addresses = ''
unix_socket_directories = '$scratch'
unix_socket_permissions = 0700
port = $port
CONFIG
env -i PATH="$PATH" LC_ALL=C pg_ctl -D "$scratch/db" -l "$scratch/server.log" -w -t 20 start >/dev/null

sql() {
    env -i PATH="$PATH" LC_ALL=C psql -X --no-password -v ON_ERROR_STOP=1         --host "$scratch" --port "$port" --username fixture_admin --dbname postgres "$@"
}

sql -Atc 'SELECT version()'
sql -f tests/integration/fixture-supabase.sql >/dev/null
for migration in supabase/migrations/*.sql; do
    if [[ ! -f "$migration" ]]; then
        printf 'No SQL migrations were found.\n' >&2
        exit 1
    fi
    printf 'Applying %s\n' "$migration"
    sql -f "$migration" >/dev/null
done
for fixture in tests/integration/*-sql.sql; do
    sql -f "$fixture"
done
