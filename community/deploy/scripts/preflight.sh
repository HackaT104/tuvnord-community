#!/usr/bin/env bash
# Kiểm tra máy đang chạy LMS có nhận thêm Community được không. CHỈ ĐỌC: không cài, không sửa, không khởi động lại gì.
# Không in mật khẩu, địa chỉ IP hay nội dung cấu hình. Dùng: sudo ./preflight.sh community.tuvnordvn.com
set -uo pipefail
export LC_ALL=C
DOMAIN="${1:?thiếu tên miền, ví dụ: ./preflight.sh community.tuvnordvn.com}"
[[ "$DOMAIN" =~ ^[a-z0-9.-]+$ ]] || { echo "tên miền không hợp lệ" >&2; exit 2; }
[ "$(id -u)" = 0 ] || { echo "cần chạy bằng sudo để đọc đủ thông tin" >&2; exit 2; }
BAD=0
ok() { printf 'ĐẠT    %s\n' "$1"; }
warn() { printf 'LƯU Ý  %s\n' "$1"; }
bad() { printf 'CHẶN   %s\n' "$1"; BAD=$((BAD + 1)); }

. /etc/os-release
if [ "$ID-$VERSION_ID" = ubuntu-24.04 ] && [ "$(uname -m)" = x86_64 ]; then ok "Ubuntu 24.04, x86_64"; else bad "cần Ubuntu 24.04 x86_64, máy này là $ID $VERSION_ID $(uname -m)"; fi

# Lúc quét PDF cần khoảng 1 GB, API và database khoảng 0,5 GB, và phải còn 500 MB trống cho LMS.
MEM=$(awk '/^MemAvailable/{print int($2/1024)}' /proc/meminfo)
if [ "$MEM" -ge 2500 ]; then ok "RAM khả dụng $MEM MB"
elif [ "$MEM" -ge 2000 ]; then warn "RAM khả dụng $MEM MB: vừa đủ, sẽ sát ngưỡng lúc quét PDF"
else bad "RAM khả dụng $MEM MB, cần ít nhất 2000 MB"; fi
DISK=$(df -Pm / | awk 'NR==2{print $4}')
if [ "$DISK" -ge 20000 ]; then ok "đĩa trống $((DISK / 1024)) GB"; else bad "đĩa trống $((DISK / 1024)) GB, cần 20 GB"; fi

for p in 5433 8090 8092 8093; do
  # Lệnh ss lỗi thì phải là CHẶN, không được hiểu nhầm thành cổng trống.
  if ! L=$(ss -Hltn "sport = :$p" 2>/dev/null); then bad "không đọc được cổng $p (thiếu lệnh ss)"
  elif [ -n "$L" ]; then bad "cổng $p đã có chương trình khác dùng"; else ok "cổng $p còn trống"; fi
done
if docker compose version >/dev/null 2>&1; then ok "có Docker Compose"; else bad "thiếu Docker Compose"; fi
if systemctl is-active --quiet caddy; then
  # Bằng user caddy: chạy bằng root có thể tạo tệp log mà dịch vụ Caddy không ghi được.
  if runuser -u caddy -- caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null 2>&1; then ok "Caddy đang chạy, Caddyfile hợp lệ"
  else bad "Caddyfile hiện tại không hợp lệ: Caddy sẽ sập ở lần khởi động sau, phải sửa trước"; fi
else bad "Caddy không chạy"; fi

if [ -d /opt/community ] || [ -d /etc/community ]; then warn "đã có thư mục Community từ trước"; else ok "chưa từng cài Community"; fi
if dpkg-query -W -f='${Status}' clamav-daemon 2>/dev/null | grep -q 'install ok'; then warn "đã có clamav-daemon, nó chiếm hơn 1 GB RAM"; fi

if getent ahosts "$DOMAIN" >/dev/null; then ok "$DOMAIN đã có DNS"; else warn "$DOMAIN chưa có DNS"; fi

# Không cài thêm gì lên máy khi LMS chưa có bản sao lưu mới. Có bản mới rồi thì thiếu lịch sao lưu hằng đêm chỉ là lưu ý.
NEW=$(find /var/backups/lms -type f -name 'db-*' -size +0 -mtime -2 2>/dev/null | head -1)
if [ -n "$NEW" ]; then ok "LMS có bản sao lưu database trong 48 giờ"; else bad "không thấy bản sao lưu database LMS nào trong 48 giờ ở /var/backups/lms"; fi
if systemctl is-active --quiet cron; then ok "cron đang chạy"; else warn "cron không chạy: LMS KHÔNG được sao lưu hằng đêm. Phải có lịch sao lưu trước khi mở cho nhóm thử"; fi

echo
if [ "$BAD" -gt 0 ]; then echo "Còn $BAD mục CHẶN. Chưa nên cài."; exit 1; fi
echo "Máy sẵn sàng."
