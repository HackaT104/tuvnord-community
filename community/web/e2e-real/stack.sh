#!/usr/bin/env bash
# Dựng stack THẬT cho e2e: DB tạm e2e_real (mặc định cluster 127.0.0.1:55432; đổi bằng PGHOST/PGPORT) + binary community-api (debug) :8090. Web do Playwright chạy.
# Dùng: stack.sh start | restart-api (giữ DB) | stop. Chỉ dữ liệu giả; không chạm production.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PIDF=/tmp/e2e_api.pid
SCANF=/tmp/e2e_scan.pid
export SCAN_LOCK=/tmp/e2e_scan.lock # test giữ khóa này để tạm dừng việc quét
UPDIR=/tmp/e2e_uploads # thư mục riêng của e2e, xóa khi start/stop
export PGHOST="${PGHOST:-127.0.0.1}" PGPORT="${PGPORT:-55432}"
api_start() {
  U=$PGHOST:$PGPORT
  DATABASE_URL=postgres://community_app@$U/e2e_real SEARCH_DATABASE_URL=postgres://community_search@$U/e2e_real \
  WORKER_DATABASE_URL=postgres://community_worker@$U/e2e_real LMS_HMAC_KEY=e2e-only-key-not-secret LMS_AUTHORIZE_URL=http://127.0.0.1:1/authorize \
  ALLOWED_ORIGIN=http://127.0.0.1:4174 INSECURE_COOKIES=1 UPLOAD_DIR="$UPDIR" BIND=127.0.0.1:8090 \
  nohup "$ROOT/target/debug/community-api" >/tmp/e2e_api.log 2>&1 &
  echo $! > "$PIDF"
  for i in $(seq 1 50); do curl -s -o /dev/null http://127.0.0.1:8090/api/me && break; sleep 0.2; done
}
api_stop() {
  [ -f "$PIDF" ] || return 0
  P="$(cat "$PIDF")"
  kill "$P" 2>/dev/null || true
  for i in $(seq 1 100); do kill -0 "$P" 2>/dev/null || break; sleep 0.1; done
  rm -f "$PIDF"
}
# Trình quét thật, bộ mẫu thử chỉ có EICAR (nạp tức thì).
scan_stop() {
  [ -f "$SCANF" ] || return 0
  kill "$(cat "$SCANF")" 2>/dev/null || true
  rm -f "$SCANF"
}
scan_start() {
  SCAN_DATABASE_URL=postgres://community_scan@$PGHOST:$PGPORT/e2e_real UPLOAD_DIR="$UPDIR" SCAN_INTERVAL_SECS=1 \
  CLAMAV_DB_DIR="$ROOT/crates/scan/tests/clamdb" RUST_LOG=info nohup "$ROOT/target/debug/community-scan" >/tmp/e2e_scan.log 2>&1 &
  echo $! > "$SCANF"
}
case "${1:-}" in
start)
  api_stop
  scan_stop
  rm -rf "$UPDIR"
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS e2e_real WITH (FORCE)' -c 'CREATE DATABASE e2e_real OWNER community_owner'
  for f in "$ROOT"/migrations/*.sql; do psql -q -U community_owner -d e2e_real -v ON_ERROR_STOP=1 -f "$f" >/dev/null 2>&1; done
  psql -q -U community_owner -d e2e_real -f "$ROOT/deploy/db/grants.sql" >/dev/null
  for f in seed seed_chat; do psql -q -U postgres -d e2e_real -v ON_ERROR_STOP=1 -f "$ROOT/web/e2e-real/$f.sql" >/dev/null; done
  api_start
  scan_start
  ;;
restart-api) api_stop; api_start ;;
stop)
  api_stop
  scan_stop
  rm -rf "$UPDIR"
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS e2e_real WITH (FORCE)' || true
  ;;
*) echo "usage: $0 start|restart-api|stop" >&2; exit 2;;
esac
