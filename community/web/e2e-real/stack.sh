#!/usr/bin/env bash
# Dựng stack THẬT cho e2e: DB tạm e2e_real (mặc định cluster 127.0.0.1:55432; đổi bằng PGHOST/PGPORT) + binary community-api (debug) :8090 + LMS giả :8091. Web do Playwright chạy.
# Dùng: stack.sh start | restart-api (giữ DB) | stop. Chỉ dữ liệu giả; không chạm production.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PIDF=/tmp/e2e_api.pid
SCANF=/tmp/e2e_scan.pid
export SCAN_LOCK=/tmp/e2e_scan.lock # test giữ khóa này để tạm dừng việc quét
LMSF=/tmp/e2e_lms.pid
LMS_USERS=/tmp/e2e_lms_accounts.tsv # tên đăng nhập + mật khẩu ngẫu nhiên của tài khoản thử
UPDIR=/tmp/e2e_uploads # thư mục riêng của e2e, xóa khi start/stop
export PGHOST="${PGHOST:-127.0.0.1}" PGPORT="${PGPORT:-55432}"
api_start() {
  U=$PGHOST:$PGPORT
  DATABASE_URL=postgres://community_app@$U/e2e_real SEARCH_DATABASE_URL=postgres://community_search@$U/e2e_real \
  WORKER_DATABASE_URL=postgres://community_worker@$U/e2e_real LMS_AUTHORIZE_URL=http://127.0.0.1:8091/sso/authorize \
  LMS_DATABASE_URL=postgres://community_reader@$U/e2e_lms METRICS_BIND=127.0.0.1:8092 \
  LMS_HTTP_URL=http://127.0.0.1:8091 ALLOWED_ORIGIN=http://127.0.0.1:4174 UPLOAD_DIR="$UPDIR" BIND=127.0.0.1:8090 \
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
lms_stop() {
  [ -f "$LMSF" ] || return 0
  kill "$(cat "$LMSF")" 2>/dev/null || true
  rm -f "$LMSF" "$LMS_USERS"
}
lms_start() {
  rm -f "$LMS_USERS"
  export FAKE_LMS_DATABASE_URL=postgres://postgres@$PGHOST:$PGPORT/e2e_lms
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS e2e_lms WITH (FORCE)' -c 'CREATE DATABASE e2e_lms'
  (umask 077; "$ROOT/target/debug/fake-lms" init 2 >"$LMS_USERS")
  # Khóa e2e-a có ảnh bìa ở LMS, e2e-b thì chưa. Hai khóa này không có ai ghi danh nên không ảnh hưởng đồng bộ.
  psql -q -U postgres -d e2e_lms -v ON_ERROR_STOP=1 -v img="$(base64 -w0 "$ROOT/web/e2e-real/cover.webp")" <<'SQL'
INSERT INTO fake_lms.thumbnails VALUES ('0190a0b0-0000-7000-8000-000000000001/0190a0b0-0000-7000-8000-000000000002.webp', decode(:'img', 'base64'));
INSERT INTO fake_lms.courses VALUES ('e2e-a', 'Khóa A', true, '0190a0b0-0000-7000-8000-000000000001/0190a0b0-0000-7000-8000-000000000002.webp'), ('e2e-b', 'Khóa B', true, NULL);
SQL
  COMMUNITY_CALLBACK_URL=http://127.0.0.1:4174/auth/callback BIND=127.0.0.1:8091 RUST_LOG=info \
  nohup "$ROOT/target/debug/fake-lms" >/tmp/e2e_lms.log 2>&1 &
  echo $! > "$LMSF"
  for i in $(seq 1 50); do curl -sf -o /dev/null http://127.0.0.1:8091/healthz && break; sleep 0.1; done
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
  lms_stop
  rm -rf "$UPDIR"
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS e2e_real WITH (FORCE)' -c 'CREATE DATABASE e2e_real OWNER community_owner'
  MIGRATE_DATABASE_URL=postgres://community_owner@$PGHOST:$PGPORT/e2e_real "$ROOT/target/debug/community-migrate"
  for f in seed seed_chat; do psql -q -U postgres -d e2e_real -v ON_ERROR_STOP=1 -f "$ROOT/web/e2e-real/$f.sql" >/dev/null; done
  lms_start
  api_start
  scan_start
  ;;
restart-api) api_stop; api_start ;;
stop)
  api_stop
  scan_stop
  lms_stop
  rm -rf "$UPDIR"
  psql -q -U postgres -c 'DROP DATABASE IF EXISTS e2e_real WITH (FORCE)' -c 'DROP DATABASE IF EXISTS e2e_lms WITH (FORCE)' || true
  ;;
*) echo "usage: $0 start|restart-api|stop" >&2; exit 2;;
esac
