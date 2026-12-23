#!/usr/bin/env bash
# Sao lưu database và tệp đính kèm vào /var/backups/community/<giờ>[-tag]. Tệp không đổi được hardlink với bản trước nên ít tốn chỗ.
# CHƯA có bản ngoài máy: hỏng ổ đĩa là mất cả hai (quyết định S5).
. "$(dirname "$(readlink -f "$0")")/lib.sh"
KEEP_DAYS="${KEEP_DAYS:-7}"
TAG=''
[ "${1:-}" = --tag ] && TAG="-$2"
need_root
lock 1800
wait_db
install -d -m 700 "$BACKUPS"
PREV="$(find "$BACKUPS" -mindepth 1 -maxdepth 1 -type d -name '2*' ! -name '*.partial' | sort | tail -1)"
OUT="$BACKUPS/$(date -u +%Y%m%dT%H%M%SZ)$TAG"
TMP="$OUT.partial"
trap 'rm -rf "$TMP"' EXIT
install -d -m 700 "$TMP"
# Database trước, tệp sau: mọi tệp mà bản dump nhắc tới đều đã nằm trên đĩa.
counts "$DB" >"$TMP/counts"
docker exec community-db pg_dump -U postgres -Fc "$DB" >"$TMP/db.dump"
docker exec -i community-db pg_restore -l <"$TMP/db.dump" >/dev/null || die "bản dump không đọc được"
rsync -a --delete ${PREV:+--link-dest="$PREV/uploads"} "$STATE/uploads/" "$TMP/uploads/"
(cd "$TMP" && sha256sum db.dump counts >SHA256SUMS && find uploads -type f | wc -l >files)
current >"$TMP/release"
sync -f "$TMP"
mv "$TMP" "$OUT"
# Chỉ xóa bản cũ SAU khi bản mới đã xong.
find "$BACKUPS" -mindepth 1 -maxdepth 1 -type d -mtime "+$KEEP_DAYS" ! -path "$OUT" -exec rm -rf {} +
say "đã sao lưu: $OUT ($(du -sh "$OUT" | cut -f1), $(cat "$OUT/files") tệp)"
