#!/bin/bash
# Checks every SQL query in the backend's source against the real schema and
# records the result in backend/.sqlx, which is committed.
#
# The compiler uses those records to verify queries (their columns and types)
# without needing a database, in CI and on any machine. Run this after
# changing a query or a migration. With --check it changes nothing and fails
# if the records are out of date.
#
# Needs Docker and sqlx-cli (cargo install sqlx-cli).
set -euo pipefail
cd "$(dirname "$0")/.."

container="$(docker run --detach --rm --env POSTGRES_PASSWORD=postgres --publish 127.0.0.1::5432 postgres:18)"
trap 'docker stop "$container" >/dev/null' EXIT

port="$(docker port "$container" 5432/tcp | sed 's/.*://')"
export DATABASE_URL="postgres://postgres:postgres@127.0.0.1:$port/postgres"
until docker exec "$container" pg_isready --quiet --username postgres; do sleep 0.5; done
# The server restarts once while it initialises; wait for the final start.
sleep 2
until docker exec "$container" pg_isready --quiet --username postgres; do sleep 0.5; done

sqlx migrate run --source migrations
cargo sqlx prepare "$@"
