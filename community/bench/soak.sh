#!/usr/bin/env bash
# Chạy bền: 1.000 kết nối WebSocket đứng yên + 500 kết nối vào ra liên tục + tải HTTP trộn. Dữ liệu giả, cluster tạm.
#   soak.sh <giây> <tin chat/giây> <hành động HTTP/giây> <thư mục ảnh mẫu> <thư mục kết quả>
set -euo pipefail
cd "$(dirname "$0")/.."
SECS=$1; RATE=$2; RPS=$3; IMG=$4; OUT=$5; mkdir -p "$OUT"
U=${PGHOST:-127.0.0.1}:${PGPORT:-55432}
export UPLOAD_DIR=${UPLOAD_DIR:-/tmp/bench_uploads} SEARCH_DATABASE_URL=postgres://community_search@$U/bench_ws
rm -rf /tmp/bench_uploads
WORKER=1 bench/ws.sh up 2000 100
P="psql -q -h ${U%:*} -p ${U#*:} -U postgres -d bench_ws"
$P -c "INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) SELECT gen_random_uuid(), ('00000000-0000-4003-8000-'||lpad((g%20)::text,12,'0'))::uuid, ('00000000-0000-4002-8000-'||lpad(((g%20)*100+g%100)::text,12,'0'))::uuid, 'Câu hỏi mẫu '||g||' về đánh giá rủi ro', 'Kiểm toán nội bộ, tài sản, hồ sơ số '||g, '<p>x</p>' FROM generate_series(1,20000) g; ANALYZE"
export SERVER_PID; SERVER_PID=$(cat /tmp/bench_ws.pid)
L=target/release/examples/ws_load
$L --conns 1000 --per-channel 100 --rate "$RATE" --secs "$SECS" > "$OUT/ws.txt" &
W=$!
( end=$((SECONDS + SECS - 30)); while [ $SECONDS -lt $end ]; do $L --first 1000 --conns 500 --per-channel 100 --rate 5 --secs 20 --stalled 5 || true; done ) > "$OUT/churn.txt" &
C=$!
node bench/soak.mjs "$SECS" "$RPS" "$IMG" "$OUT/samples.jsonl" > "$OUT/http.txt" || true
wait $W $C || true
cp /tmp/bench_ws.log "$OUT/server.log"
grep VmHWM /proc/"$SERVER_PID"/status > "$OUT/end.txt"; sleep 20; grep VmRSS /proc/"$SERVER_PID"/status >> "$OUT/end.txt"; ls /proc/"$SERVER_PID"/fd | wc -l >> "$OUT/end.txt"
