#!/usr/bin/env bash
# Khôi phục: restore.sh /var/backups/community/<bản> --yes
# Dữ liệu hiện tại KHÔNG bị xóa: database được đổi tên, thư mục tệp được chuyển sang bên. Mọi người phải đăng nhập lại.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
need_root
lock
SRC="$(readlink -f "${1:?dùng: restore.sh <thư mục sao lưu> --yes}")"
[ -s "$SRC/db.dump" ] || die "không thấy $SRC/db.dump"
(cd "$SRC" && sha256sum --quiet -c SHA256SUMS) || die "bản sao lưu bị hỏng"
[ "$(find "$SRC/uploads" -type f | wc -l)" = "$(cat "$SRC/files")" ] || die "bản sao lưu thiếu tệp đính kèm"
[ "${2:-}" = --yes ] || die "sẽ thay dữ liệu đang chạy bằng $SRC. Thêm --yes để làm thật"
wait_db
T="$(date -u +%Y%m%d%H%M%S)"
NEWDB="${DB}_restore_$T"
trap 'sql -c "DROP DATABASE IF EXISTS $NEWDB WITH (FORCE)" || true' EXIT

# Nạp vào database mới khi hệ thống vẫn chạy; hỏng ở bước này thì chưa ai bị ảnh hưởng.
say "nạp database"
sql -c "CREATE DATABASE $NEWDB OWNER community_owner"
docker exec -i community-db pg_restore -U postgres --exit-on-error -d "$NEWDB" <"$SRC/db.dump"
diff <(counts "$NEWDB") "$SRC/counts" || say "CẢNH BÁO: số dòng lệch với lúc sao lưu (có người ghi giữa lúc đếm và lúc dump)"
# Phiên trong bản cũ có thể đã bị thu hồi sau lúc sao lưu.
sql -d "$NEWDB" -c "DELETE FROM sessions"
sql -c "REVOKE CONNECT ON DATABASE $NEWDB FROM PUBLIC" \
  -c "GRANT CONNECT ON DATABASE $NEWDB TO community_app, community_worker, community_search, community_scan"
say "chép tệp đính kèm"
rsync -a --chown=community:community "$SRC/uploads/" "$STATE/uploads.new-$T/"
chmod 750 "$STATE/uploads.new-$T"

say "dừng dịch vụ và đổi sang dữ liệu khôi phục"
systemctl stop community-api community-scan
sql -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '$DB'" >/dev/null
if [ -n "$(sql -c "SELECT 1 FROM pg_database WHERE datname='$DB'")" ]; then sql -c "ALTER DATABASE $DB RENAME TO ${DB}_old_$T"; fi
sql -c "ALTER DATABASE $NEWDB RENAME TO $DB"
[ ! -d "$STATE/uploads" ] || mv "$STATE/uploads" "$STATE/uploads.old-$T"
mv "$STATE/uploads.new-$T" "$STATE/uploads"
if [ -e "$BASE/current" ]; then
  migrate "$BASE/current"
  systemctl start community-api community-scan
  wait_ready 30 || die "API không sẵn sàng. Dữ liệu cũ còn ở database ${DB}_old_$T và $STATE/uploads.old-$T"
fi
say "đã khôi phục. Kiểm tra xong thì xóa dữ liệu cũ: database ${DB}_old_$T, thư mục $STATE/uploads.old-$T"
