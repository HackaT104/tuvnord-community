#!/usr/bin/env bash
# Chạy 5 phút một lần. Báo khi một vấn đề xuất hiện, nhắc lại mỗi 6 giờ, và báo khi hết.
# Kênh báo: tệp thực thi /etc/community/alert nhận nội dung qua stdin (quyết định S4). Chưa có thì chỉ ghi vào journal.
# Script này không báo được khi cả máy chết: cần thêm dịch vụ theo dõi từ bên ngoài.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
need_root
# shellcheck disable=SC1091
[ -r "$ETC/check.env" ] && . "$ETC/check.env"
MIN_MEM_MB="${MIN_MEM_MB:-500}"
S=/var/lib/community-check
NOW="$(date +%s)"
install -d -m 700 "$S"
P="$(mktemp)"
trap 'rm -f "$P"' EXIT
bad() { printf '%s\t%s\n' "$1" "$2" >>"$P"; } # khóa ổn định, nội dung

systemctl is-active -q community-api || bad api "community-api không chạy"
systemctl is-active -q community-scan || bad scan "community-scan không chạy: PDF mới sẽ bị khóa"
[ ! -s "$ETC/sso.env" ] || systemctl is-active -q community-sso || bad sso "community-sso không chạy: không ai đăng nhập mới được"
wait_ready 3 || bad ready "API không sẵn sàng (/readyz)"
if M="$(curl -sf -m 5 http://127.0.0.1:8092/metrics)"; then
  v() { awk -v n="$1" '$1==n {printf "%d", $2; f=1} END {if (!f) print 0}' <<<"$M"; }
  [ "$(v community_outbox_oldest_seconds)" -lt 600 ] || bad outbox "thông báo bị dồn: sự kiện chờ lâu nhất $(v community_outbox_oldest_seconds) giây"
  [ "$(v community_outbox_dead)" = 0 ] || bad outbox-dead "$(v community_outbox_dead) sự kiện đã hết số lần thử"
  [ "$(v community_scan_oldest_seconds)" -lt 1800 ] || bad scan-queue "tệp chờ quét virus đã $(v community_scan_oldest_seconds) giây"
  [ "$(v community_lms_sync_held)" = 0 ] || bad lms-held "LMS báo $(v community_lms_sync_held) người mất quyền, bất thường; chưa khóa ai"
  UP="$(systemctl show -p ActiveEnterTimestampMonotonic --value community-api)"
  UP=$(($(cut -d. -f1 /proc/uptime) - UP / 1000000))
  LAST="$(v community_lms_sync_last_ok_timestamp_seconds)"
  [ "$UP" -lt 1800 ] || [ $((NOW - LAST)) -lt 1800 ] || bad lms-sync "chưa đồng bộ được với LMS quá 30 phút"
else
  bad metrics "không đọc được số liệu vận hành"
fi
MEM="$(awk '/^MemAvailable/ {print int($2/1024)}' /proc/meminfo)"
[ "$MEM" -ge "$MIN_MEM_MB" ] || bad mem "RAM khả dụng còn $MEM MB"
for d in / "$STATE" "$BACKUPS"; do
  U="$(df --output=pcent "$d" 2>/dev/null | tail -1 | tr -dc 0-9)"
  [ "${U:-0}" -lt 85 ] || bad "disk$(df --output=source "$d" | tail -1)" "ổ đĩa chứa $d đã dùng $U%"
done
[ -n "$(find "$BACKUPS" -mindepth 1 -maxdepth 1 -type d ! -name '*.partial' -mmin -1560 2>/dev/null | head -1)" ] || bad backup "không có bản sao lưu nào trong 26 giờ"
[ -n "$(find /var/lib/clamav -name 'daily.c?d' -mtime -3 2>/dev/null | head -1)" ] || bad clamav "mẫu virus không được cập nhật quá 3 ngày"

send() {
  if [ -x "$ETC/alert" ]; then printf '%s\n' "$1" | timeout 30 "$ETC/alert"; else logger -p daemon.err -t community-check -- "$1"; fi
}
FAIL=0
while IFS=$'\t' read -r k msg; do
  f="$S/${k//\//_}"
  [ -e "$f" ] && [ $((NOW - $(stat -c %Y "$f"))) -lt 21600 ] && continue
  # Chỉ đánh dấu khi gửi được; không gửi được thì lần sau thử lại.
  if send "[Community] $(hostname): $msg"; then echo "$msg" >"$f"; else FAIL=1; fi
done < <(sort -u -t$'\t' -k1,1 "$P")
KEYS="|$(cut -f1 "$P" | tr / _ | tr '\n' '|')"
for f in "$S"/*; do
  [ -e "$f" ] || continue
  case "$KEYS" in *"|$(basename "$f")|"*) continue ;; esac
  if send "[Community] $(hostname): đã hết: $(cat "$f")"; then rm -f "$f"; else FAIL=1; fi
done
[ "$FAIL" = 0 ] || die "không gửi được cảnh báo"
