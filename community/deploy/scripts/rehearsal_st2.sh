# Phần hai của bài diễn tập (rehearsal.sh nạp tệp này): chat, quét virus thật, cô lập của các unit, dựng lại trên máy đã xóa sạch.
# shellcheck shell=bash
# shellcheck disable=SC2154
# PDF có tệp đính kèm nén, nội dung lấy từ stdin. EICAR ghép lúc chạy để kho mã không chứa chuỗi đó.
pdf() {
  python3 -Ic '
import sys, zlib
s = zlib.compress(sys.stdin.buffer.read())
sys.stdout.buffer.write(b"%PDF-1.4\n1 0 obj\n<</Type/Catalog/Names<</EmbeddedFiles<</Names[(a)3 0 R]>>>>>>\nendobj\n"
  b"3 0 obj\n<</Type/Filespec/F(a.com)/EF<</F 4 0 R>>>>\nendobj\n"
  b"4 0 obj\n<</Type/EmbeddedFile/Filter/FlateDecode/Length " + str(len(s)).encode() + b">>\nstream\n" + s +
  b"\nendstream\nendobj\ntrailer\n<</Root 1 0 R>>\n%%EOF\n")'
}
upload() { api POST "/api/communities/$C0/attachments?name=$1" -H 'Content-Type: application/pdf' --data-binary "@$W/$1" | jq -r .id; }
scan_of() { psqlc -d community -c "SELECT scan FROM attachments WHERE id = '$1'"; }
until_scan() { # $1 = id, $2 = trạng thái cần, $3 = số giây
  for _ in $(seq "$3"); do [ "$(scan_of "$1")" = "$2" ] && return 0; sleep 1; done
  return 1
}

step "Chat qua HTTPS và WebSocket"
C0="$(psqlc -d community -c "SELECT id FROM communities WHERE lms_ref = 'staging-khoa-0'")"
login "$W/gv" giangvien
as_gv() { local p="$1"; shift; curl -sf -b "$W/gv" -X POST -H "Origin: $SITE" -H 'Content-Type: application/json' "$SITE$p" "$@"; }
CH="$(curl -sf -b "$W/gv" "$SITE/api/communities/$C0/channels" | jq -r '.[0].id')" # kênh có sẵn; chỉ quản trị mới tạo được kênh
TP="$(as_gv "/api/channels/$CH/chat-topics" -d '{"title":"Chủ đề thử","body_md":"Xin chào"}' | jq -r .topic_id)"
ticket() { curl -sf -b "$1" -X POST -H "Origin: $SITE" "$SITE/api/ws/ticket" | jq -r .ticket; }
cat >"$W/chat.mjs" <<'EOF'
const [site, channel, topic, ...tickets] = process.argv.slice(2);
const wss = await Promise.all(tickets.map((ticket) => new Promise((ok, no) => {
  const ws = new WebSocket(site.replace("https", "wss") + "/ws", { headers: { origin: site } });
  ws.onopen = () => ws.send(JSON.stringify({ type: "hello", ticket, channel_ids: [channel] }));
  ws.addEventListener("message", (e) => { if (JSON.parse(e.data).type === "ready") ok(ws); });
  ws.onclose = (e) => no(new Error("đóng " + e.code)); ws.onerror = (e) => no(new Error("lỗi " + (e.message || e.error)));
})));
const frames = [];
wss[1].addEventListener("message", (e) => frames.push(e.data));
const send = async (n) => {
  const from = frames.length, t = performance.now();
  wss[0].send(JSON.stringify({ type: "send", topic_id: topic, body_md: `Tin ${n} qua WebSocket`, idempotency_key: `dien-tap-000${n}` }));
  while (performance.now() - t < 15000) {
    const f = frames.slice(from).find((x) => x.includes(`Tin ${n} qua`) || x.includes("resync_required"));
    if (f) return console.log(`  tin ${n}:`, f.includes("resync_required") ? "máy chủ báo tải lại" : "tới thẳng", "sau", Math.round(performance.now() - t), "ms") ?? f.includes("resync_required");
    await new Promise((r) => setTimeout(r, 5));
  }
  throw new Error(`tin ${n}: không tới, cũng không có tín hiệu tải lại`);
};
await send(1);
if (await send(2)) throw new Error("tin 2 phải tới thẳng");
process.exit(0);
EOF
# Cắt đúng kết nối mà API dùng để nghe tin mới: tin gửi trong lúc nối lại không được mất âm thầm.
cut_listener() { # chờ tối đa 30 giây: API có thể còn đang nối lại sau bước khởi động PostgreSQL
  for _ in $(seq 60); do
    [ "$(psqlc -d community -c "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity WHERE datname = 'community' AND query ILIKE 'LISTEN%'")" = 1 ] && return 0
    sleep 0.5
  done
  return 1
}
TK1="$(ticket "$W/jar")" TK2="$(ticket "$W/gv")"
that "cắt được kết nối nghe tin" cut_listener
that "học viên gửi, giảng viên nhận được hoặc được báo tải lại" env NODE_EXTRA_CA_CERTS="$W/ca.crt" "$NODE" "$W/chat.mjs" "$SITE" "$CH" "$TP" "$TK1" "$TK2"
eq "$(curl -sf -b "$W/gv" "$SITE/api/chat-topics/$TP/messages?limit=100" | grep -o 'Tin [12] qua WebSocket' | sort -u | wc -l)" 2 "tải lại thì thấy đủ cả hai tin"

step "Bộ mẫu virus thật (freshclam)"
[ "$(systemctl show -p ActiveState --value community-freshclam)" = activating ] || systemctl start --no-block community-freshclam
for _ in $(seq 600); do
  [ "$(systemctl show -p ActiveState --value community-freshclam)" = activating ] || break
  sleep 1
done
journalctl -u community-freshclam --no-pager -o cat | grep -E "updated|up-to-date|ERROR|WARNING|Peak|peak" | tail -8 || true
eq "$(systemctl show -p Result --value community-freshclam)" success "freshclam chạy xong trong unit bị giới hạn"
eq "$(find /var/lib/clamav -name 'main.c?d' -o -name 'daily.c?d' -mtime -3 | wc -l)" 2 "có đủ bộ mẫu, mẫu hằng ngày còn mới"

step "Quét virus thật"
echo "Tài liệu bình thường" | pdf >"$W/sach.pdf"
printf '%s%s%s' 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-' 'STANDARD-ANTIVIRUS-' 'TEST-FILE!$H+H*' | pdf >"$W/virus.pdf"
systemctl restart community-scan # đo lại đỉnh RAM từ đầu
SECONDS=0
GOOD="$(upload sach.pdf)" BAD="$(upload virus.pdf)"
eq "$(status "/api/attachments/$GOOD") $(status "/api/attachments/$BAD")" "409 409" "chưa quét xong thì chưa ai tải được"
api POST "/api/communities/$C0/questions" -H 'Content-Type: application/json' \
  -d "{\"title\":\"Câu hỏi có tệp\",\"body_md\":\"Xem tệp [sach.pdf](attachment:$GOOD) [virus.pdf](attachment:$BAD)\"}" >/dev/null
that "tệp sạch được mở khóa" until_scan "$GOOD" clean 180
that "tệp có EICAR bị chặn" until_scan "$BAD" infected 180
echo "  từ lúc tải lên tới lúc có kết quả: ${SECONDS} giây; đỉnh RAM của unit: $(($(systemctl show -p MemoryPeak --value community-scan) / 1048576)) MB (trần 1300)"
psqlc -d community -c "SELECT '  mẫu: ' || scan_detail FROM attachments WHERE id = '$BAD'"
eq "$(status "/api/attachments/$GOOD") $(status "/api/attachments/$BAD")" "200 409" "tải được tệp sạch, không tải được tệp bị chặn"
login "$W/jar"
for _ in $(seq 20); do N="$(api GET /api/notifications | grep -c file_blocked || true)"; [ "$N" = 1 ] && break; sleep 1; done
eq "$N" 1 "người đăng nhận thông báo tệp bị chặn"

step "Vượt trần RAM lúc quét"
systemctl set-property --runtime community-scan MemoryMax=300M
RESTARTS="$(systemctl show -p NRestarts -p MainPID community-scan)"
echo "Tài liệu thứ hai" | pdf >"$W/hai.pdf"
TWO="$(upload hai.pdf)"
for _ in $(seq 90); do T="$(psqlc -d community -c "SELECT scan_attempts FROM attachments WHERE id = '$TWO'")"; [ "$T" -ge 1 ] && break; sleep 1; done
eq "$([ "$T" -ge 1 ] && echo thử)$(scan_of "$TWO")$(status "/api/attachments/$TWO")" "thửpending409" "clamscan bị dừng, tệp vẫn khóa"
that "đúng là bị dừng vì hết RAM" grep -qE '^oom_kill [1-9]' /sys/fs/cgroup/system.slice/community-scan.service/memory.events
eq "$(systemctl show -p NRestarts -p MainPID community-scan)" "$RESTARTS" "trình quét không bị khởi động lại"
eq "$(status /api/me)" 200 "API không bị ảnh hưởng"
systemctl set-property --runtime community-scan MemoryMax=1300M
psqlc -d community -c "UPDATE attachments SET scanned_at = now() - interval '2 hours' WHERE id = '$TWO'"
that "đủ RAM trở lại thì tệp được quét và mở khóa" until_scan "$TWO" clean 120

step "Cô lập của các unit"
# Chạy cùng một đoạn thử trong bản sao của unit (chỉ đổi lệnh chạy) và ở ngoài. Ở ngoài phải "được", nếu không thì phép thử vô nghĩa.
# Bỏ địa chỉ 127.*: máy CI trỏ một số tên miền về proxy trong máy.
NET="$(for h in pypi.org deb.debian.org github.com; do getent ahostsv4 "$h"; done | awk '$1 !~ /^127\./ {print $1; exit}')"
echo "  địa chỉ internet dùng để thử: $NET"
DOC="$(find /var/lib/community/uploads -type f | head -1)"
cat >/opt/community/probe.sh <<EOF
#!/bin/bash
t() { local n="\$1"; shift; if timeout 5 "\$@" >/dev/null 2>&1; then echo -n "\$n=được "; else echo -n "\$n=chặn "; fi; }
t internet bash -c 'exec 3<>/dev/tcp/$NET/443'
t dns getent hosts pypi.org
t database bash -c 'exec 3<>/dev/tcp/127.0.0.1/5433'
t đọc-tệp head -c1 '$DOC'
t ghi-tệp touch "$(dirname "$DOC")/thu-\$\$"
t ghi-chỗ-khác touch /var/tmp/community-thu/x
t xem-tiến-trình-khác test -e /proc/1
t bí-mật head -c1 /etc/community/api.env
echo
EOF
chmod 755 /opt/community/probe.sh
install -d -m 777 /var/tmp/community-thu
probe_in() { # $1 = unit gốc; chạy bằng user community để quyền tệp thông thường không che mất lớp cô lập
  sed -E "s|^ExecStart=.*|ExecStart=/opt/community/probe.sh|; s|^User=.*|User=community|; /^(Restart|RestartSec|StateDirectory|StateDirectoryMode|EnvironmentFile)=/d; s|^\[Service\]|[Service]\nType=oneshot\nRemainAfterExit=yes|" \
    "/etc/systemd/system/$1.service" >/run/systemd/system/community-probe.service
  systemctl daemon-reload
  systemctl restart community-probe # RemainAfterExit: xong mà không giữ lại thì systemd quên InvocationID
  journalctl --sync
  journalctl _SYSTEMD_INVOCATION_ID="$(systemctl show -p InvocationID --value community-probe)" -o cat --no-pager | grep internet= | sed 's/ *$//'
}
eq "$(runuser -u community -- /opt/community/probe.sh | sed 's/ *$//')" \
  "internet=được dns=được database=được đọc-tệp=được ghi-tệp=được ghi-chỗ-khác=được xem-tiến-trình-khác=được bí-mật=chặn" "ngoài unit: phép thử có tác dụng"
eq "$(probe_in community-scan)" \
  "internet=chặn dns=chặn database=được đọc-tệp=được ghi-tệp=chặn ghi-chỗ-khác=chặn xem-tiến-trình-khác=chặn bí-mật=chặn" "trong unit quét"
eq "$(probe_in community-api | sed 's/dns=[^ ]* //')" \
  "internet=chặn database=được đọc-tệp=được ghi-tệp=được ghi-chỗ-khác=chặn xem-tiến-trình-khác=chặn bí-mật=chặn" "trong unit API"
systemctl stop community-probe
rm -rf /run/systemd/system/community-probe.service /opt/community/probe.sh /var/tmp/community-thu
find /var/lib/community/uploads -name 'thu-*' -delete
systemctl daemon-reload

step "Mất máy: xóa sạch, dựng lại từ bản sao lưu"
systemctl start community-backup.service
B="$(find /var/backups/community -mindepth 1 -maxdepth 1 | sort | tail -1)"
cp -a "$B" "$W/ngoai-may"
snapshot() { psqlc -d community -c "SELECT 'q', count(*), md5(string_agg(title || body_md, '|' ORDER BY id)) FROM questions UNION ALL SELECT 'chat', count(*), md5(string_agg(body_md, '|' ORDER BY id)) FROM chat_messages UNION ALL SELECT 'tệp', count(*), md5(string_agg(id || scan, '|' ORDER BY id)) FROM attachments"; }
snapshot >"$W/truoc"
sha256sum /etc/community/*.env >"$W/etc-cu"
docker exec community-db pg_dump -U postgres -Fc fake_lms >"$W/lms.dump" # LMS nằm ở nơi khác, không mất theo
kill "$FAKE_PID"
systemctl disable -q --now community-api community-scan community-backup.timer community-check.timer community-freshclam.timer
rm -rf /etc/systemd/system/community-*
systemctl daemon-reload
docker rm -f community-db >/dev/null
docker volume rm community-pgdata >/dev/null
rm -rf /opt/community /etc/community /var/lib/community /var/lib/community-scan /var/lib/community-check /var/backups/community
userdel community-scan
userdel community
caddy_base
systemctl reload caddy
that "không còn gì của Community" test ! -e /opt/community -a ! -e /etc/community -a -z "$(docker volume ls -q -f name=community)"
SECONDS=0
"${INSTALL[@]}"
psqlc -c 'CREATE DATABASE fake_lms'
export FAKE_LMS_DATABASE_URL
FAKE_LMS_DATABASE_URL="postgres://postgres:$(cat /etc/community/db-superuser)@127.0.0.1:5433/fake_lms"
"$FAKE" init 1 >/dev/null # chỉ để có role; dữ liệu lấy từ bản dump
psqlc -c 'DROP DATABASE fake_lms' -c 'CREATE DATABASE fake_lms'
docker exec -i community-db pg_restore -U postgres --exit-on-error -d fake_lms <"$W/lms.dump"
echo "ALTER ROLE community_reader PASSWORD '$READER'" | psqlc
start_fake
"$W/a/deploy/scripts/deploy.sh" "$DIR/community-$A.tar.gz"
"$CUR/restore.sh" "$W/ngoai-may" --yes
ok "từ máy trống tới lúc chạy lại: ${SECONDS} giây (dữ liệu rất ít)"
snapshot >"$W/sau"
that "câu hỏi, chat, tệp giống hệt trước khi mất máy" diff "$W/truoc" "$W/sau"
if sha256sum --quiet -c "$W/etc-cu" >/dev/null 2>&1; then fail "mật khẩu phải được sinh mới"; else ok "mật khẩu database được sinh mới"; fi
login "$W/jar"
eq "$(status /api/me) $(status "/api/attachments/$GOOD") $(status "/api/attachments/$BAD")" "200 200 409" "đăng nhập, tệp sạch tải được, tệp bị chặn vẫn bị chặn"
eq "$(cover) $(status "$C2")" "$C2 200" "ảnh bìa có lại từ bản sao lưu, không cần LMS"
upload sach.pdf >"$W/id"
that "trình quét chạy với mật khẩu mới" until_scan "$(cat "$W/id")" clean 120
