#!/usr/bin/env bash
# Tạo lại DB bench9 từ migration + grants (cluster tạm 127.0.0.1:55432). Dùng cho benchmark S9.
set -euo pipefail
export PGHOST=127.0.0.1 PGPORT=55432
cd "$(dirname "$0")/.."
su postgres -c "psql -q -c 'DROP DATABASE IF EXISTS bench9 WITH (FORCE)'" 2>/dev/null || psql -q -U postgres -c 'DROP DATABASE IF EXISTS bench9 WITH (FORCE)'
psql -q -U postgres -c 'CREATE DATABASE bench9 OWNER community_owner'
for f in migrations/*.sql; do psql -q -U community_owner -d bench9 -v ON_ERROR_STOP=1 -f "$f" 2>&1 | grep -v NOTICE || true; done
psql -q -U community_owner -d bench9 -f deploy/db/grants.sql
