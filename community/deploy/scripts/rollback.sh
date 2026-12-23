#!/usr/bin/env bash
# Quay lại bản trước (hoặc bản nêu tên): rollback.sh [phiên bản]. KHÔNG đụng database: lược đồ tương thích ngược một phiên bản.
# Muốn đưa cả dữ liệu về lúc trước thì dùng restore.sh.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
need_root
lock
NOW="$(current)"
if [ -n "${1:-}" ]; then TO="$BASE/releases/$1"; else TO="$(cat "$BASE/previous" 2>/dev/null || true)"; fi
{ [ -n "$TO" ] && [ -x "$TO/bin/community-api" ]; } || die "không có bản để quay lại. Đang có: $(ls "$BASE/releases")"
[ "$TO" != "$NOW" ] || die "bản $(basename "$TO") đang chạy rồi"
activate "$TO"
wait_ready 30 || die "$(basename "$TO") không sẵn sàng; xem journalctl -u community-api"
echo "$NOW" >"$BASE/previous"
say "đang chạy $(basename "$TO")"
