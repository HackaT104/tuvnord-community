#!/usr/bin/env bash
# Diễn tập các script triển khai trên máy CI dùng một lần (systemd + Docker thật, dữ liệu giả). KHÔNG chạy ở máy khác.
# Dùng: rehearsal.sh <thư mục có gói A> <phiên bản A> <binary fake-lms> <node> <thư mục giữ bộ mẫu virus giữa các lần chạy>
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] && [ "$(id -u)" = 0 ] && [ ! -e /etc/community ] || { echo "chỉ chạy bằng root trên máy CI trống" >&2; exit 2; }
DIR="$(readlink -f "$1")" A="$2" FAKE="$(readlink -f "$3")" NODE="$4" SIGS="$5"
W="$(mktemp -d)"
H=community.test
SITE="https://$H"
CUR=/opt/community/current/deploy/scripts
trap 'echo "HỎNG ở dòng $LINENO" >&2; ss -ltnp; journalctl -u community-api -u community-scan -u community-freshclam -u caddy -n 40 --no-pager -o cat; docker logs --tail 20 community-db' ERR
step() { printf '\n=== %s\n' "$*"; }
ok() { echo "  đạt: $*"; }
fail() { echo "  KHÔNG ĐẠT: $*" >&2; false; }
# Không viết `lệnh && ok`: khi lệnh hỏng, bash bỏ qua lặng lẽ và bài diễn tập xanh giả.
eq() { if [ "$1" = "$2" ]; then ok "$3"; else fail "$3 (được '$1', cần '$2')"; fi; }
that() { local m="$1"; shift; if "$@"; then ok "$m"; else fail "$m"; fi; }
refuses() { local m="$1"; shift; if "$@" >"$W/out" 2>&1; then cat "$W/out"; fail "$m"; else ok "$m"; fi; }
running() { basename "$(readlink -f /opt/community/current)"; }
# Gói giả làm phiên bản khác: cùng nội dung, đổi tên; hàm $2 sửa nội dung trước khi đóng.
repack() {
  local d="$W/p/community-$1"
  mkdir -p "$d"
  tar xzf "$DIR/community-$A.tar.gz" -C "$d" --strip-components=1
  echo "$1" >"$d/VERSION"
  "$2" "$d"
  (cd "$d" && rm SHA256SUMS && find . -type f ! -name SHA256SUMS -print0 | xargs -0 sha256sum >"$W/sums" && mv "$W/sums" SHA256SUMS)
  tar czf "$DIR/community-$1.tar.gz" -C "$W/p" "community-$1"
  (cd "$DIR" && sha256sum "community-$1.tar.gz" >"community-$1.tar.gz.sha256")
}
# Đăng nhập thật qua HTTPS và LMS giả; cookie phiên nằm trong $1, người dùng $2 (mặc định hocvien1).
login() {
  rm -f "$1"
  local loc back u="${2:-hocvien1}" pw
  pw="$(awk -v u="$u" '$1==u {print $2}' "$W/logins")"
  loc="$(curl -sf -c "$1" -o /dev/null -w '%{redirect_url}' "$SITE/auth/login")"
  back="$(curl -s -o /dev/null -w '%{redirect_url}' --data-urlencode "login=$u" --data-urlencode "password=$pw" \
    -d "${loc#*\?}" http://127.0.0.1:8091/sso/authorize)"
  curl -sf -b "$1" -c "$1" -o /dev/null "$back"
}
api() { local m="$1" p="$2"; shift 2; curl -sf -b "$W/jar" -X "$m" -H "Origin: $SITE" "$SITE$p" "$@"; }
status() { curl -s -b "$W/jar" -o /dev/null -w '%{http_code}' "$SITE$1"; }
psqlc() { docker exec -i community-db psql -X -q -At -v ON_ERROR_STOP=1 -U postgres "$@"; }

step "Caddy với chứng chỉ nội bộ"
ports() { ss -Hltnp 'sport = :80 or sport = :443'; }
ports
echo "127.0.0.1 $H" >>/etc/hosts
# Chỉ nghe 127.0.0.1: máy CI của GitHub có sẵn một proxy ở 127.0.0.2:443.
caddy_base() { printf '{\n\tlocal_certs\n\tdefault_bind 127.0.0.1\n}\n' >/etc/caddy/Caddyfile; }
caddy_base
systemctl restart caddy

step "Cài đặt"
mkdir "$W/a"
tar xzf "$DIR/community-$A.tar.gz" -C "$W/a" --strip-components=1
READER="$(openssl rand -hex 16)"
export LMS_DATABASE_URL="postgres://community_reader:$READER@127.0.0.1:5433/fake_lms"
INSTALL=("$W/a/deploy/scripts/install.sh" --domain "$H" --lms-authorize-url http://127.0.0.1:8091/sso/authorize --with-caddy)
sha256sum /etc/caddy/Caddyfile >"$W/caddyfile"
python3 -Ic 'import socket, time; s = socket.create_server(("127.0.0.1", 443)); time.sleep(600)' &
BUSY=$!
sleep 1
refuses "cổng 443 bị chiếm: cài đặt báo lỗi" "${INSTALL[@]}"
that "Caddyfile được trả lại nguyên vẹn" sha256sum --quiet -c "$W/caddyfile"
eq "$(systemctl is-active caddy)" active "Caddy vẫn chạy với cấu hình cũ"
kill "$BUSY"
wait "$BUSY" 2>/dev/null || true
ports
"${INSTALL[@]}"
sha256sum /etc/community/* >"$W/etc1"
"${INSTALL[@]}" >/dev/null
that "chạy lại không đổi bí mật hay cấu hình" sha256sum --quiet -c "$W/etc1"
eq "$(find /etc/community -name '*.env' -perm 600 -user root | wc -l)" 4 "4 tệp bí mật chỉ root đọc được"
eq "$(grep -c "import /etc/community" /etc/caddy/Caddyfile)" 1 "chỉ một dòng import trong Caddyfile"
eq "$(ss -Hltn 'sport = :5433' | awk '{print $4}' | sort -u | paste -sd' ')" 127.0.0.1:5433 "PostgreSQL chỉ nghe trong máy"

step "LMS giả (database riêng trong cùng cluster)"
psqlc -c 'CREATE DATABASE fake_lms'
FAKE_LMS_DATABASE_URL="postgres://postgres:$(cat /etc/community/db-superuser)@127.0.0.1:5433/fake_lms"
export FAKE_LMS_DATABASE_URL
"$FAKE" init 3 >"$W/logins"
echo "ALTER ROLE community_reader PASSWORD '$READER'" | psqlc
start_fake() {
  COMMUNITY_CALLBACK_URL="$SITE/auth/callback" BIND=127.0.0.1:8091 "$FAKE" >"$W/fake.log" 2>&1 &
  FAKE_PID=$!
  sleep 1
}
start_fake

step "Triển khai lần đầu ($A)"
# Không bắt máy chủ ClamAV gửi lại cả bộ mẫu ở mỗi lần đẩy mã; freshclam vẫn cập nhật phần chênh.
if ls "$SIGS"/*.c?d >/dev/null 2>&1; then install -p -m 644 -o clamav -g clamav "$SIGS"/*.c?d /var/lib/clamav/; fi
"$W/a/deploy/scripts/deploy.sh" "$DIR/community-$A.tar.gz"
eq "$(running)" "$A" "đang chạy $A"
CA="$(find /var/lib/caddy -name root.crt | head -1)"
cp "$CA" "$W/ca.crt"
export CURL_CA_BUNDLE="$W/ca.crt"
eq "$(curl -s -o "$W/index" -D "$W/h" -w '%{http_code}' "$SITE/")" 200 "trang chủ qua HTTPS"
that "có CSP" grep -qi '^content-security-policy: default-src' "$W/h"
that "có HSTS" grep -qi '^strict-transport-security' "$W/h"
JS="$(grep -o '/assets/[^"]*\.js' "$W/index" | head -1)"
curl -sf -o /dev/null -D "$W/h" "$SITE$JS"
that "tệp giao diện được lưu lâu dài" grep -qi 'cache-control: public.*immutable' "$W/h"
eq "$(status /assets/khong-co.js)" 404 "tệp giao diện thiếu trả 404"
icon() { curl -s -o /dev/null -w '%{http_code} %{content_type} %{size_download}' "$SITE/$1"; }
that "favicon.ico là ảnh ($(icon favicon.ico))" grep -qE '^200 image/(x-icon|vnd.microsoft.icon) 2375$' <<<"$(icon favicon.ico)"
eq "$(icon icon.png)" "200 image/png 678" "icon.png là ảnh"
eq "$(status /c/abc)" 200 "đường dẫn của ứng dụng trả trang chủ"
for p in metrics readyz; do
  curl -s -o "$W/got" "$SITE/$p"
  that "/$p không lộ ra ngoài" cmp -s "$W/got" "$W/index"
done

step "Dùng thử qua HTTPS"
login "$W/jar"
eq "$(status /api/me)" 200 "đăng nhập"
C="$(api GET /api/communities | jq -r '[.. | objects | select(.kind? == "course")][0].id')"
ask() { api POST "/api/communities/$C/questions" -H 'Content-Type: application/json' -d "{\"title\":\"$1\",\"body_md\":\"Nội dung thử của bài diễn tập\"}" >/dev/null; }
titles() { psqlc -d community -c "SELECT title FROM questions ORDER BY created_at" | paste -sd'|'; }
ask "Câu hỏi trước khi sao lưu"
CAT="$(api GET "/api/communities/$C/categories" | jq -r '.[] | select(.posting == "everyone") | .id' | head -1)"
eq "$(api POST "/api/categories/$CAT/topics" -H 'Content-Type: application/json' -d '{"title":"Thảo luận đầu tiên","body_md":"Chưa ai tạo chuyên mục nào"}' | jq -r .title)" "Thảo luận đầu tiên" "học viên mở được thảo luận ngay sau khi cài"
eq "$(api GET /api/categories)" "[]" "học viên không quản lý được chuyên mục"
login "$W/quantri" quantri
eq "$(curl -sf -b "$W/quantri" "$SITE/api/categories" | jq -r --arg c "$C" 'any(.[]; .id == $c)')" true "quản trị LMS quản trị được khóa không ghi danh"
eq "$(curl -s -o /dev/null -w '%{http_code}' -b "$W/quantri" -H "Origin: $SITE" -H 'Content-Type: application/json' -d '{"name":"Thông báo","posting":"staff"}' "$SITE/api/communities/$C/categories")" 201 "quản trị LMS tạo được chuyên mục"
printf 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==' | base64 -d >"$W/a.png"
FILE="$(api POST "/api/communities/$C/attachments?name=anh.png" -H 'Content-Type: image/png' --data-binary "@$W/a.png" | jq -r .id)"
eq "$(status "/api/attachments/$FILE")" 200 "tải tệp lên và tải về"
eq "$(head -c 7000000 /dev/zero | curl -s -b "$W/jar" -H "Origin: $SITE" -o /dev/null -w '%{http_code}' --data-binary @- "$SITE/api/communities/$C/attachments?name=to.png")" 413 "tệp quá lớn bị chặn"
eq "$(psqlc -d community -c "SELECT count(*) FROM rate_limits WHERE bucket LIKE 'login:ip:127.0.0.1%'")" 1 "API thấy đúng địa chỉ người dùng qua Caddy"

step "Dùng trang đăng nhập LMS có sẵn (community-sso)"
L=lms.test
echo "127.0.0.1 $L" >>/etc/hosts
eq "$(systemctl is-active community-sso || true)" inactive "chưa cấu hình thì cầu đăng nhập không chạy"
echo "ALTER ROLE community_sso PASSWORD '$READER'" | psqlc
SSO_DATABASE_URL="postgres://community_sso:$READER@127.0.0.1:5433/fake_lms" LMS_ME_URL=http://127.0.0.1:8091/api/v1/me \
  "$W/a/deploy/scripts/install.sh" --domain "$H" --lms-authorize-url "https://$L/sso/authorize" >/dev/null
eq "$(stat -c '%a %U' /etc/community/sso.env)" "600 root" "tệp bí mật chỉ root đọc được"
# LMS giả tự có /sso/authorize; cầu phải thắng dù site LMS có reverse_proxy cho mọi đường dẫn.
printf '\n%s {\n\timport /etc/community/lms-sso.caddy\n\treverse_proxy 127.0.0.1:8091\n}\n' "$L" >>/etc/caddy/Caddyfile
runuser -u caddy -- caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null 2>&1
systemctl reload caddy
systemctl restart community-sso
sleep 2
LMSPW="$(awk '$1=="hocvien2" {print $2}' "$W/logins")"
# In mã HTTP rồi địa chỉ chuyển tới; $1 = cookie phiên LMS.
sso() {
  local loc
  rm -f "$W/sso"
  loc="$(curl -sf -c "$W/sso" -o /dev/null -w '%{redirect_url}' "$SITE/auth/login")"
  curl -s -o "$W/out" -w '%{http_code} %{redirect_url}' -H "Cookie: lms_session=$1" "https://$L/sso/authorize?${loc#*\?}"
}
eq "$(sso "$LMSPW")" "403 " "mặc định chưa mở cho ai"
sed -i "s/^SSO_MODE=.*/SSO_MODE=pilot/; s/^SSO_PILOT_USERS=.*/SSO_PILOT_USERS=$(psqlc -d fake_lms -c "SELECT id FROM fake_lms.accounts WHERE login='hocvien2'")/" /etc/community/sso.env
systemctl restart community-sso
sleep 2
eq "$(sso sai)" "303 https://$L/login" "chưa đăng nhập LMS thì được chuyển tới trang đăng nhập LMS, không có mã"
eq "$(sso "$(awk '$1=="hocvien1" {print $2}' "$W/logins")")" "403 " "ngoài nhóm thử thì không vào được"
# Ảnh đại diện từ LMS; $1 = cookie phiên, còn lại là tham số curl. In mã HTTP rồi thân.
avatar() { local c="$1"; shift; curl -s -w ' %{http_code}' -H "Cookie: lms_session=$c" -H 'Sec-Fetch-Site: same-origin' "$@" "https://$L/sso/avatar"; }
choose() { avatar "$1" -X PUT -H 'Content-Type: application/json' -d "{\"avatar\":$2}"; }
eq "$(avatar "$LMSPW")" '{"avatar":null} 200' "chưa vào Community lần nào: chưa có ảnh"
eq "$(choose "$LMSPW" 12)" '{"avatar":12} 200' "đổi được ảnh từ LMS khi chưa có tài khoản Community"
eq "$(choose "$LMSPW" 25 | tail -c 3) $(choose "$LMSPW" '"abc"' | tail -c 3) $(avatar sai | tail -c 3)" "400 400 401" "giá trị sai và chưa đăng nhập bị từ chối"
eq "$(avatar "$(awk '$1=="hocvien1" {print $2}' "$W/logins")" | tail -c 3)" 403 "ngoài nhóm thử thì không dùng được ảnh"
eq "$(curl -s -o /dev/null -w '%{http_code}' -X PUT -H "Cookie: lms_session=$LMSPW" -H 'Sec-Fetch-Site: cross-site' -H 'Content-Type: application/json' -d '{"avatar":1}' "https://$L/sso/avatar")" 403 "trang khác không đổi được ảnh"
N=0
for i in $(seq 24); do
  curl -sf -D "$W/h" -o "$W/anh" "https://$L/sso/avatars/$i.webp"
  if grep -qi '^content-type: image/webp' "$W/h" && grep -qi '^cache-control: public, max-age=86400' "$W/h" &&
    cmp -s "$W/anh" "$(find /opt/community/current/web/assets -name "avatar-$(printf %02d "$i")-*.webp")"; then N=$((N + 1)); fi
done
eq "$N" 24 "đủ 24 ảnh, đúng số thứ tự như giao diện Community"
# Tắt cầu: đường dẫn nào đi sang cầu thì 502, còn lại do LMS trả lời.
systemctl stop community-sso
via() { local p; for p in "$@"; do curl -s -o /dev/null -w '%{http_code} ' "https://$L$p"; done; }
eq "$(via /sso/authorize /sso/avatar /sso/unread /sso/avatars/1.webp /sso/avatars/24.webp)" "502 502 502 502 502 " "đúng các đường dẫn đã khai đi sang cầu"
eq "$(via /sso/avatars/0.webp /sso/avatars/25.webp /sso/avatars/01.webp /sso/avatars/ /sso/avatarx /sso/avatar/x /sso/unread/x /sso/khac)" "404 404 404 404 404 404 404 404 " "không mở cả /sso/*"
systemctl start community-sso
sleep 2
R="$(sso "$LMSPW")"
eq "${R%%\?*}" "303 $SITE/auth/callback" "đã đăng nhập LMS thì được chuyển thẳng vào Community"
curl -sf -b "$W/sso" -c "$W/sso" -o /dev/null "${R#303 }"
eq "$(curl -s -b "$W/sso" "$SITE/api/me" | jq -r .display_name)" "Học viên Thử 2" "đúng người, không hỏi mật khẩu lần nào"
ME2="$(curl -s -b "$W/sso" "$SITE/api/me" | jq -r .id)"
shown() { curl -s -b "$W/sso" "$SITE/api/avatars?ids=$ME2" | jq -r '.[0].avatar'; }
eq "$(shown)" 12 "lần đầu vào Community thấy đúng ảnh đã chọn ở LMS"
curl -sf -o /dev/null -b "$W/sso" -X PUT -H "Origin: $SITE" -H 'Content-Type: application/json' -d '{"avatar":7}' "$SITE/api/me/avatar"
eq "$(avatar "$LMSPW")" '{"avatar":7} 200' "đổi ở Community thì LMS thấy"
eq "$(choose "$LMSPW" 9) $(shown)" '{"avatar":9} 200 9' "đổi ở LMS thì Community thấy"
# Số chưa đọc cho LMS: đúng bằng tổng hai số trên giao diện Community.
unread() { curl -s -w ' %{http_code}' -H "Cookie: lms_session=$1" -H 'Sec-Fetch-Site: same-origin' "https://$L/sso/unread"; }
mine() { psqlc -d community -c "SELECT count(*) FROM $1 WHERE user_id = '$ME2'"; }
psqlc -d community -c "INSERT INTO notifications(user_id, community_id, type, object_kind, object_id) SELECT '$ME2', community_id, 'moderated_restore', 'question', gen_random_uuid() FROM memberships WHERE user_id = '$ME2' LIMIT 1"
S0="$(mine sessions)"
N="$(curl -s -b "$W/sso" "$SITE/api/unread" | jq '[.[] | .notifications + .messages] | add')"
that "có thông báo chưa đọc để kiểm" test "$N" -ge 1
eq "$(unread "$LMSPW")" "{\"unread\":$N} 200" "LMS đọc được số chưa đọc, đúng bằng số ở Community"
eq "$(unread sai | tail -c 3) $(unread "$(awk '$1=="hocvien1" {print $2}' "$W/logins")")" '401 {"unread":0} 200' "chưa đăng nhập: 401; ngoài nhóm thử: 0"
eq "$(mine sessions)" "$S0" "hỏi số chưa đọc không tạo phiên Community"
eq "$(curl -s -o /dev/null -w '%{http_code}' "https://$L/healthz")" 200 "các đường dẫn khác của LMS như cũ"
ps -o rss= -C community-sso

step "Ảnh bìa khóa học từ LMS"
# Hai ảnh thật có sẵn trong gói; ở đây đóng vai ảnh bìa trên LMS.
thumb() { # $1 = số thứ tự, $2 = tệp ảnh
  { printf "INSERT INTO fake_lms.thumbnails VALUES ('0190a0b0-0000-7000-8000-000000000001/0190a0b0-0000-7000-8000-00000000000%s.webp', decode('" "$1"
    base64 -w0 "$2"
    printf "', 'base64'));\n"; } | psqlc -d fake_lms
}
one() { find /opt/community/current/web/assets -name "$1-*.webp" | head -1; }
thumb 1 "$(one audit-team)"
thumb 2 "$(one health-safety)"
listed() { psqlc -d fake_lms -c "UPDATE fake_lms.courses SET $1 WHERE id = 'staging-khoa-0'"; }
path() { echo "thumbnail_path = '0190a0b0-0000-7000-8000-000000000001/0190a0b0-0000-7000-8000-00000000000$1.webp'"; }
cover() { api GET /api/communities | jq -r '.. | objects | select(.name? == "ISO 27001 – Đánh giá viên nội bộ") | .cover_url'; }
# Khởi động lại để có một lượt chép ngay, không đợi 5 phút.
pull() {
  systemctl restart community-api
  for _ in $(seq 30); do [ "$(status /api/me)" = 200 ] && break; sleep 1; done
  sleep 2
}
eq "$(cover)" null "chưa có ảnh bìa: giao diện dùng ảnh minh họa"
# Máy này không có LMS ở cổng 8080 mặc định; chỉ bài diễn tập mới cần tệp này.
install -d /etc/systemd/system/community-api.service.d
printf '[Service]\nEnvironment=LMS_HTTP_URL=http://127.0.0.1:8091\n' >/etc/systemd/system/community-api.service.d/dien-tap.conf
systemctl daemon-reload
listed "$(path 1)"
pull
C1="$(cover)"
eq "$(curl -s -b "$W/jar" -o "$W/bia" -D "$W/h" -w '%{http_code} %{content_type}' "$SITE$C1")" "200 image/webp" "ảnh bìa phục vụ từ tên miền Community"
that "đúng từng byte như ở LMS" cmp -s "$W/bia" "$(one audit-team)"
that "trình duyệt được giữ ảnh lâu" grep -qi '^cache-control: private.*immutable' "$W/h"
eq "$(curl -s -o /dev/null -w '%{http_code}' "$SITE$C1")" 401 "chưa đăng nhập thì không xem được"
listed "$(path 2)"
pull
C2="$(cover)"
that "đổi ảnh ở LMS thì địa chỉ ảnh đổi" test "$C1" != "$C2" -a "$C2" != null
listed "published = false"
pull
eq "$(cover)" "$C2" "khóa ngừng phát hành: giữ ảnh"
kill "$FAKE_PID"
pull
eq "$(cover) $(status "$C2")" "$C2 200" "LMS tắt: ảnh đã chép vẫn hiện"
start_fake

step "Sao lưu"
systemctl start community-backup.service
B="$(find /var/backups/community -mindepth 1 -maxdepth 1 | sort | tail -1)"
eq "$(cat "$B/files")" "$(find /var/lib/community/uploads -type f | wc -l)" "đủ tệp đính kèm"
ask "Câu hỏi sau khi sao lưu"

step "Nâng cấp"
# Máy cài từ bản trước 0016: chưa có role và tệp avatar.env.
rm /etc/community/avatar.env
psqlc -d community -c "DROP OWNED BY community_avatar" -c "DROP ROLE community_avatar"
repack B true
sha256sum /etc/community/* >"$W/etc2"
"$CUR/deploy.sh" "$DIR/community-B.tar.gz"
eq "$(running)" B "đang chạy B"
eq "$(cover)" "$C2" "ảnh bìa còn nguyên sau khi cập nhật"
eq "$(status /api/me)" 200 "phiên đăng nhập còn nguyên"
sleep 2
R="$(sso "$LMSPW")"
eq "$(avatar "$LMSPW" | tail -c 3) ${R%% *}" "503 303" "chưa cấp quyền: ảnh báo 503, đăng nhập vẫn chạy"
curl -sf -b "$W/sso" -c "$W/sso" -o /dev/null "${R#303 }"
"$CUR/enable-avatar.sh"
"$CUR/enable-avatar.sh"
sleep 2
eq "$(avatar "$LMSPW")" '{"avatar":9} 200' "cấp quyền xong: ảnh đã chọn còn nguyên"
eq "$(choose "$LMSPW" 3) $(shown)" '{"avatar":3} 200 3' "đổi được ảnh sau khi cập nhật"
that "cập nhật không đổi tệp cấu hình đang có" sha256sum --quiet -c "$W/etc2"
eq "$(stat -c '%a %U' /etc/community/avatar.env)" "600 root" "avatar.env chỉ root đọc được"
T="$(find /var/backups/community -maxdepth 1 -name '*truoc-B')"
that "có bản sao lưu trước khi nâng cấp" test -s "$T/db.dump"
eq "$(find "$T/uploads" -type f -links 1 | wc -l)" 0 "tệp cũ dùng chung chỗ với bản sao lưu trước"

step "Gói bị sửa và gói hỏng"
cp "$DIR/community-B.tar.gz" "$DIR/community-sua.tar.gz"
sed 's/community-B/community-sua/' "$DIR/community-B.tar.gz.sha256" >"$DIR/community-sua.tar.gz.sha256"
printf x >>"$DIR/community-sua.tar.gz"
refuses "từ chối gói sai mã băm" "$CUR/deploy.sh" "$DIR/community-sua.tar.gz"
break_api() { printf '#!/bin/sh\nexit 1\n' >"$1/bin/community-api"; }
repack hong break_api
refuses "bản hỏng làm deploy báo lỗi" "$CUR/deploy.sh" "$DIR/community-hong.tar.gz"
that "nói rõ đã quay lại bản nào" grep -q "đã quay lại B" "$W/out"
eq "$(running) $(status /api/me)" "B 200" "tự quay lại B và vẫn phục vụ"

step "Quay lui bằng tay"
SECONDS=0
"$CUR/rollback.sh"
eq "$(running) $(status /api/me)" "$A 200" "quay lại $A trong ${SECONDS} giây"

step "Khôi phục"
refuses "không có --yes thì không làm gì" "$CUR/restore.sh" "$B"
eq "$(titles)" "Câu hỏi trước khi sao lưu|Câu hỏi sau khi sao lưu" "dữ liệu chưa bị đụng"
cp -a "$B" "$W/hong"
printf x >>"$W/hong/db.dump"
refuses "từ chối bản sao lưu hỏng" "$CUR/restore.sh" "$W/hong" --yes
rm -f "$(find /var/lib/community/uploads -type f | head -1)"
SECONDS=0
"$CUR/restore.sh" "$B" --yes
ok "khôi phục trong ${SECONDS} giây"
eq "$(titles)" "Câu hỏi trước khi sao lưu" "dữ liệu về đúng lúc sao lưu"
eq "$(status /api/me)" 401 "phiên cũ không dùng lại được"
login "$W/jar"
eq "$(status /api/me) $(status "/api/attachments/$FILE")" "200 200" "đăng nhập lại, tệp đã mất có lại"
ask "Câu hỏi sau khi khôi phục"
ok "ghi được dữ liệu mới"

step "Cảnh báo"
printf '#!/bin/sh\ncat >>%s/alerts\n' "$W" >/etc/community/alert
chmod 700 /etc/community/alert
systemctl start community-check.service
cat "$W/alerts" 2>/dev/null || true
: >"$W/alerts"
systemctl stop community-scan
systemctl start community-check.service
systemctl start community-check.service
eq "$(grep -c 'community-scan không chạy' "$W/alerts")" 1 "dịch vụ dừng: báo đúng một lần"
systemctl start community-scan
systemctl start community-check.service
eq "$(grep -c 'đã hết: community-scan' "$W/alerts")" 1 "báo khi đã hết"

step "Khởi động lại PostgreSQL"
docker restart community-db >/dev/null
for _ in $(seq 30); do [ "$(status /api/me)" = 200 ] && break; sleep 1; done
eq "$(status /api/me)" 200 "API tự nối lại"
eq "$(systemctl show -p NRestarts --value community-api)" 0 "API không bị khởi động lại lần nào"

. "$(dirname "$(readlink -f "$0")")/rehearsal_st2.sh"

step "Tài nguyên lúc rảnh"
systemctl show community-api -p MemoryCurrent -p MemoryPeak
docker stats --no-stream --format '{{.Name}} {{.MemUsage}}' community-db
kill "$FAKE_PID"
mkdir -p "$SIGS"
cp -pf /var/lib/clamav/*.c?d "$SIGS/"
chmod -R a+rX "$SIGS"
trap - ERR
printf '\nDIỄN TẬP ĐẠT\n'
