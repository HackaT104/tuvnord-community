#!/usr/bin/env bash
# Chuẩn bị máy: gói hệ thống, người dùng, bí mật, PostgreSQL. Chạy lại vô hại: không ghi đè bí mật hay cấu hình đã có.
# Dùng:  LMS_DATABASE_URL=postgres://community_reader:...@127.0.0.1:5432/lms \
#        ./install.sh --domain community.example --lms-authorize-url https://lms.example/sso/authorize [--with-caddy]
# Dùng trang đăng nhập LMS có sẵn: thêm biến SSO_DATABASE_URL=postgres://community_sso:...; khi đó --lms-authorize-url là
# https://<tên miền LMS>/sso/authorize và cần một dòng import trong site LMS (caddy/lms-sso.caddy).
# Địa chỉ LMS có mật khẩu nên nhận qua biến môi trường, không qua tham số (tham số ai trong máy cũng thấy).
# --with-caddy: thêm dòng import vào /etc/caddy/Caddyfile và nạp lại. Không có cờ này thì script không đụng tới Caddy.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
HERE="$(dirname "$(readlink -f "$0")")/.."
DOMAIN='' AUTHORIZE='' CADDY=''
while [ $# -gt 0 ]; do
  case "$1" in
  --domain) DOMAIN="$2"; shift 2 ;;
  --lms-authorize-url) AUTHORIZE="$2"; shift 2 ;;
  --with-caddy) CADDY=1; shift ;;
  *) die "tham số lạ: $1" ;;
  esac
done
need_root
lock
[[ "$DOMAIN" =~ ^[a-z0-9.-]+$ ]] || die "thiếu hoặc sai --domain"
. /etc/os-release
[ "$ID-$VERSION_ID" = ubuntu-24.04 ] || die "chỉ hỗ trợ Ubuntu 24.04 (binary được build trên đó)"
docker compose version >/dev/null 2>&1 || die "cần Docker và docker compose; cài trước theo tài liệu của Docker"

say "gói hệ thống"
# needrestart của Ubuntu tự khởi động lại các dịch vụ khác (LMS, Docker) sau khi cài gói. Máy dùng chung thì không được.
export NEEDRESTART_SUSPEND=1
# Dịch vụ cập nhật mẫu gốc của Ubuntu không biết khóa chung với trình quét; dùng community-freshclam thay thế.
systemctl mask --now clamav-freshclam.service 2>/dev/null || systemctl mask clamav-freshclam.service
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends clamav clamav-freshclam rsync curl openssl >/dev/null
# Không dùng clamd; để dòng này thì đêm nào freshclam cũng ghi một dòng ERROR giả.
sed -i '/^NotifyClamd/d' /etc/clamav/freshclam.conf

say "người dùng và thư mục"
id community >/dev/null 2>&1 || useradd --system --user-group --home-dir "$STATE" --no-create-home --shell /usr/sbin/nologin community
id community-scan >/dev/null 2>&1 || useradd --system --user-group --no-create-home --shell /usr/sbin/nologin community-scan
install -d -m 755 "$BASE" "$BASE/releases"
install -d -m 755 "$ETC" # các tệp bên trong là 0600
install -d -m 750 -o community -g community "$STATE" "$STATE/uploads"
install -d -m 755 -o community-scan -g community-scan /var/lib/community-scan
# freshclam (user clamav) chỉ mở được tệp khóa đã có.
[ -e /var/lib/community-scan/lock ] || install -m 644 -o community-scan -g community-scan /dev/null /var/lib/community-scan/lock
install -d -m 700 "$BACKUPS"

say "PostgreSQL"
[ -s "$ETC/db-superuser" ] || openssl rand -hex 24 >"$ETC/db-superuser"
docker compose -f "$HERE/db/compose.yml" up -d --quiet-pull
wait_db
if [ -z "$(sql -c "SELECT 1 FROM pg_roles WHERE rolname='community_scan'")" ]; then
  sql --single-transaction <"$HERE/db/roles.sql"
fi
[ -n "$(sql -c "SELECT 1 FROM pg_database WHERE datname='$DB'")" ] || sql -c "CREATE DATABASE $DB OWNER community_owner"
sql -c "REVOKE CONNECT ON DATABASE $DB FROM PUBLIC" \
  -c "GRANT CONNECT ON DATABASE $DB TO community_app, community_worker, community_search, community_scan"

say "bí mật"
# Đặt mật khẩu mới và trả địa chỉ kết nối. Mật khẩu đi qua stdin, không nằm trên dòng lệnh.
url() {
  local p
  p="$(openssl rand -hex 24)"
  echo "ALTER ROLE $1 PASSWORD '$p';" | sql
  echo "postgres://$1:$p@127.0.0.1:5433/$DB"
}
# Ghi ra tệp tạm rồi mới đổi tên: dừng giữa chừng không để lại tệp thiếu mật khẩu.
if [ ! -s "$ETC/migrate.env" ]; then
  u="$(url community_owner)"
  echo "MIGRATE_DATABASE_URL=$u" >"$ETC/migrate.env.new" && mv "$ETC/migrate.env.new" "$ETC/migrate.env"
fi
if [ ! -s "$ETC/scan.env" ]; then
  u="$(url community_scan)"
  echo "SCAN_DATABASE_URL=$u" >"$ETC/scan.env.new" && mv "$ETC/scan.env.new" "$ETC/scan.env"
fi
if [ ! -s "$ETC/api.env" ]; then
  [ -n "${LMS_DATABASE_URL:-}" ] || die "thiếu biến LMS_DATABASE_URL"
  [ -n "$AUTHORIZE" ] || die "thiếu --lms-authorize-url"
  a="$(url community_app)" s="$(url community_search)" w="$(url community_worker)"
  cat >"$ETC/api.env.new" <<ENV
DATABASE_URL=$a
SEARCH_DATABASE_URL=$s
WORKER_DATABASE_URL=$w
LMS_DATABASE_URL=$LMS_DATABASE_URL
LMS_AUTHORIZE_URL=$AUTHORIZE
ALLOWED_ORIGIN=https://$DOMAIN
ENV
  mv "$ETC/api.env.new" "$ETC/api.env"
fi

# Mặc định chưa mở cho ai: sửa SSO_MODE trong sso.env rồi khởi động lại community-sso.
if [ -n "${SSO_DATABASE_URL:-}" ] && [ ! -s "$ETC/sso.env" ]; then
  [ -n "$AUTHORIZE" ] || die "thiếu --lms-authorize-url"
  cat >"$ETC/sso.env.new" <<ENV
SSO_DATABASE_URL=$SSO_DATABASE_URL
LMS_ME_URL=${LMS_ME_URL:-http://127.0.0.1:8080/api/v1/me}
LMS_ME_ID_POINTER=${LMS_ME_ID_POINTER:-/user/profile/id}
LMS_COOKIE=${LMS_COOKIE:-lms_session}
LMS_LOGIN_URL=${LMS_LOGIN_URL:-${AUTHORIZE%/sso/authorize}/login}
COMMUNITY_CALLBACK_URL=https://$DOMAIN/auth/callback
SSO_MODE=off
SSO_PILOT_USERS=
ENV
  mv "$ETC/sso.env.new" "$ETC/sso.env"
fi
install -m 644 "$HERE/caddy/lms-sso.caddy" "$ETC/lms-sso.caddy"

say "Caddy"
sed "s/__DOMAIN__/$DOMAIN/" "$HERE/caddy/community.caddy" >"$ETC/community.caddy"
chmod 644 "$ETC/community.caddy" # không có bí mật; Caddy chạy bằng user riêng
if [ -n "$CADDY" ]; then
  F=/etc/caddy/Caddyfile
  # Caddy có thể đang phục vụ cả LMS: hỏng ở bước nào cũng phải trả Caddyfile về đúng như trước lần chạy này.
  # Để sót dòng import lỗi thì Caddy vẫn chạy bằng cấu hình cũ, nhưng sập ở lần khởi động sau.
  cp -a "$F" "$F.before-community"
  grep -qxF "import $ETC/community.caddy" "$F" || printf '\nimport %s/community.caddy\n' "$ETC" >>"$F"
  if ! { runuser -u caddy -- caddy validate --config "$F" --adapter caddyfile >/dev/null 2>&1 && systemctl reload caddy; }; then
    cp -a "$F.before-community" "$F"
    die "Caddy không nhận cấu hình mới (xem journalctl -u caddy); đã trả lại Caddyfile cũ, các trang khác vẫn chạy"
  fi
else
  say "chưa đụng tới Caddy. Khi được phép: thêm dòng 'import $ETC/community.caddy' vào Caddyfile, 'caddy validate', rồi 'systemctl reload caddy'"
fi
say "xong. Tiếp theo: deploy.sh <gói phát hành>"
