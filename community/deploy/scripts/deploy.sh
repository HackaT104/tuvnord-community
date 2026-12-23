#!/usr/bin/env bash
# Triển khai: deploy.sh community-<phiên bản>.tar.gz  (cần tệp .sha256 đi kèm)
# Kiểm mã băm → giải nén → sao lưu → migration → chuyển bản → chờ sẵn sàng; hỏng thì tự quay lại bản trước.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
need_root
lock
PKG="$(readlink -f "${1:?dùng: deploy.sh <gói.tar.gz>}")"
for f in api.env scan.env migrate.env; do [ -s "$ETC/$f" ] || die "thiếu $ETC/$f; chạy install.sh trước"; done
(cd "$(dirname "$PKG")" && sha256sum --quiet -c "$(basename "$PKG").sha256") || die "gói sai mã băm"
NAME="$(basename "$PKG" .tar.gz)"
[[ "$NAME" =~ ^community-[A-Za-z0-9._-]+$ ]] || die "tên gói lạ"
VER="${NAME#community-}"
NEW="$BASE/releases/$VER"
PREV="$(current)"
[ "$NEW" != "$PREV" ] || { wait_ready 5 && { say "bản $VER đang chạy rồi"; exit 0; }; die "bản $VER đang được chọn nhưng không sẵn sàng"; }

say "giải nén $VER"
rm -rf "$NEW.new"
install -d -m 755 "$NEW.new"
tar xzf "$PKG" -C "$NEW.new" --strip-components=1 --no-same-owner --no-same-permissions
(cd "$NEW.new" && sha256sum --quiet -c SHA256SUMS) || die "nội dung gói sai mã băm"
chmod -R u=rwX,go=rX "$NEW.new"
rm -rf "$NEW"
mv "$NEW.new" "$NEW"

wait_db
if [ -n "$(sql -d "$DB" -c "SELECT to_regclass('public.users')")" ]; then
  say "sao lưu trước migration"
  "$NEW/deploy/scripts/backup.sh" --tag "truoc-$VER"
fi
say "migration"
migrate "$NEW" || die "migration lỗi; bản cũ vẫn đang chạy, chưa chuyển sang bản mới"

say "chuyển sang $VER"
if activate "$NEW" && wait_ready 30 && systemctl is-active -q community-scan; then
  [ -z "$PREV" ] || echo "$PREV" >"$BASE/previous"
  # Giữ 5 bản gần nhất, không bao giờ xóa bản đang chạy và bản trước nó.
  find "$BASE/releases" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' | sort -rn | tail -n +6 | cut -d' ' -f2- |
    while read -r d; do [ "$d" = "$NEW" ] || [ "$d" = "$PREV" ] || rm -rf "$d"; done
  say "đang chạy $VER"
  exit 0
fi
journalctl -u community-api -u community-scan -n 20 --no-pager -o cat >&2 || true
[ -n "$PREV" ] || die "bản đầu tiên không sẵn sàng; không có bản nào để quay lại"
say "bản $VER không sẵn sàng, quay lại $(basename "$PREV")"
activate "$PREV"
wait_ready 30 || die "bản cũ cũng không sẵn sàng; cần xử lý bằng tay"
die "đã quay lại $(basename "$PREV"). Database giữ lược đồ mới (tương thích ngược một phiên bản)"
