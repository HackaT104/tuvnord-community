#!/usr/bin/env bash
# Bench WebSocket trên cluster TẠM (mặc định 127.0.0.1:55432), dữ liệu giả, binary release.
#   ws.sh up <số người> <người mỗi community>   dựng DB bench_ws + API ở 127.0.0.1:8099
#   ws.sh run <tham số ws_load…>                 chạy một kịch bản
#   ws.sh down                                    dừng API (đúng PID đã chạy) và xóa DB
# Biến: WS_MAX_CONNS (mặc định 6000 khi bench), WORKER=1 bật worker thông báo.
set -euo pipefail
cd "$(dirname "$0")/.."
export PGHOST="${PGHOST:-127.0.0.1}" PGPORT="${PGPORT:-55432}"
PIDF=/tmp/bench_ws.pid; U=$PGHOST:$PGPORT
stop() { if [ -f $PIDF ]; then kill "$(cat $PIDF)" 2>/dev/null && while kill -0 "$(cat $PIDF)" 2>/dev/null; do sleep 0.1; done; rm -f $PIDF; fi; return 0; }
case "$1" in
up)
  stop
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS bench_ws WITH (FORCE)' -c 'CREATE DATABASE bench_ws OWNER community_owner' 2>/dev/null
  for f in migrations/*.sql; do psql -q -U community_owner -d bench_ws -v ON_ERROR_STOP=1 -f "$f" >/dev/null 2>&1; done
  psql -q -U community_owner -d bench_ws -f deploy/db/grants.sql
  psql -q -U postgres -d bench_ws -v ON_ERROR_STOP=1 -v n="$2" -v per="$3" -f bench/seed_ws.sql
  [ -n "${WORKER:-}" ] && export WORKER_DATABASE_URL=postgres://community_worker@$U/bench_ws
  DATABASE_URL=postgres://community_app@$U/bench_ws LMS_HMAC_KEY=bench-not-secret LMS_AUTHORIZE_URL=http://127.0.0.1:1/a \
  ALLOWED_ORIGIN=http://load.test INSECURE_COOKIES=1 BIND=127.0.0.1:8099 RUST_LOG=warn WS_MAX_CONNS="${WS_MAX_CONNS:-6000}" \
  nohup target/release/community-api >/tmp/bench_ws.log 2>&1 &
  echo $! > $PIDF
  for _ in $(seq 50); do curl -s -o /dev/null http://127.0.0.1:8099/readyz && break; sleep 0.1; done ;;
run) shift; psql -q -U postgres -d bench_ws -c "TRUNCATE rate_limits"; SERVER_PID=$(cat $PIDF) target/release/examples/ws_load "$@" ;;
down) stop; psql -q -U postgres -c 'DROP DATABASE IF EXISTS bench_ws WITH (FORCE)' ;;
esac
