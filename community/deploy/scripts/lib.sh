# Dùng chung cho các script vận hành (source, không chạy trực tiếp).
# shellcheck shell=bash disable=SC2034
set -euo pipefail
umask 077
BASE=/opt/community
ETC=/etc/community
STATE=/var/lib/community
BACKUPS=/var/backups/community
DB=community
export LC_ALL=C.UTF-8

say() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*"; }
die() { say "LỖI: $*" >&2; exit 1; }
need_root() { [ "$(id -u)" = 0 ] || die "phải chạy bằng root"; }
# Mỗi lúc chỉ một thao tác cài đặt, triển khai, sao lưu hay khôi phục. Script con thừa hưởng khóa của script cha.
lock() {
  [ -n "${COMMUNITY_LOCKED:-}" ] && return 0
  exec 9>/run/community-ops.lock
  flock -w "${1:-10}" 9 || die "một thao tác khác đang chạy"
  export COMMUNITY_LOCKED=1
}
# Bản đang được chọn; rỗng nếu chưa triển khai lần nào.
current() { [ ! -e "$BASE/current" ] || readlink -f "$BASE/current"; }
# psql bằng superuser qua socket trong container: không cần mật khẩu trên dòng lệnh.
sql() { docker exec -i community-db psql -X -q -At -v ON_ERROR_STOP=1 -U postgres "$@"; }
wait_db() {
  for _ in $(seq 60); do
    # -h: lúc khởi tạo lần đầu, image chạy một server tạm chỉ nghe socket.
    docker exec community-db pg_isready -q -h 127.0.0.1 -U postgres 2>/dev/null && return 0
    sleep 1
  done
  die "PostgreSQL không sẵn sàng sau 60 giây"
}
wait_ready() {
  for _ in $(seq "${1:-30}"); do
    [ "$(curl -s -m 2 -o /dev/null -w '%{http_code}' http://127.0.0.1:8090/readyz)" = 200 ] && return 0
    sleep 1
  done
  return 1
}
migrate() { # $1 = thư mục bản phát hành
  # shellcheck disable=SC1091
  (set -a; . "$ETC/migrate.env"; set +a; exec "$1/bin/community-migrate")
}
# Đặt mật khẩu mới và trả địa chỉ kết nối. Mật khẩu đi qua stdin, không nằm trên dòng lệnh.
url() {
  local p
  p="$(openssl rand -hex 24)"
  echo "ALTER ROLE $1 PASSWORD '$p';" | sql
  echo "postgres://$1:$p@127.0.0.1:5433/$DB"
}
# Quyền của community-sso trên database Community: chỉ gọi hai hàm đọc và đổi ảnh đại diện (quyền cấp trong db/grants.sql).
avatar_env() {
  local u
  [ ! -s "$ETC/avatar.env" ] || return 0
  [ -n "$(sql -c "SELECT 1 FROM pg_roles WHERE rolname='community_avatar'")" ] ||
    sql -c "CREATE ROLE community_avatar LOGIN NOSUPERUSER NOBYPASSRLS"
  u="$(url community_avatar)"
  echo "AVATAR_DATABASE_URL=$u" >"$ETC/avatar.env.new" && mv "$ETC/avatar.env.new" "$ETC/avatar.env"
}
# Số dòng của các bảng chính, để đối chiếu bản sao lưu với bản khôi phục.
counts() {
  for t in users communities memberships questions answers topics posts comments chat_messages attachments; do
    echo "$t $(sql -d "$1" -c "SELECT count(*) FROM $t")"
  done
}
# Cài unit của bản phát hành đang chọn rồi khởi động lại. Tham số: thư mục bản phát hành.
activate() {
  local f
  for f in "$1"/deploy/systemd/*; do install -m 644 "$f" "/etc/systemd/system/$(basename "$f")"; done
  systemctl daemon-reload
  # Đổi symlink nguyên tử: Caddy và systemd không bao giờ thấy lúc thiếu.
  ln -sfn "$1" "$BASE/.current.new" && mv -T "$BASE/.current.new" "$BASE/current"
  systemctl enable -q community-api community-scan community-sso community-backup.timer community-check.timer community-freshclam.timer
  systemctl start community-backup.timer community-check.timer community-freshclam.timer
  systemctl restart community-api community-scan
  # Không có sso.env thì unit tự bỏ qua. Bản cũ chưa có cầu đăng nhập thì dừng nó thay vì để lỗi lặp.
  if [ -x "$1/bin/community-sso" ]; then systemctl restart community-sso; else systemctl stop community-sso 2>/dev/null || true; fi
  # Máy mới chưa có bộ mẫu: tải ngay (chạy nền), không đợi tới đêm. Chưa có mẫu thì mọi PDF đều bị khóa.
  [ -n "$(find /var/lib/clamav -name 'main.c?d')" ] || systemctl start --no-block community-freshclam
}
