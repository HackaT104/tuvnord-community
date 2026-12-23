# Benchmark T8 — Tải chat sau tối ưu và chạy bền một giờ

**Môi trường:** container 4 nhân/16 GB; API bản release, PostgreSQL 16.15 và bộ phát tải **cùng máy**; dữ liệu giả; không qua Caddy, không TLS. Không phải VPS thật và chưa thử PG 17.

## 1. Tải chat: trước và sau ADR-022
2.000 kết nối, 100 người mỗi kênh, 20 giây mỗi lần. Độ trễ = từ lúc gửi tới lúc người khác nhận.

| Tin/giây | p95 trước | p95 sau (bản cuối) | p99 sau | CPU PostgreSQL trước → sau |
|---|---|---|---|---|
| 300 | 43 / 99 / 873 ms (ba lần) | 6,9 ms | 8,2 ms | 2,4–2,8 → 1,0 nhân |
| 500 | chưa đo | 11,2 ms | 12,9 ms | 1,5 nhân |
| 800 | chưa đo | 21,4 ms | 27,8 ms | 1,9 nhân |

Mọi khung đều tới nơi (1.600.000/1.600.000 ở 800 tin/giây), RAM API ≤ 54 MB. Bản cuối đo một lần mỗi mức; các lần đo ở giữa T8 cho 7,6–9,2 / 13,1 / 43,1 ms, nên coi khoảng đó là dao động bình thường.

## 2. Chạy bền 3.700 giây
`bash bench/soak.sh 3700 40 40 <ảnh mẫu> <kết quả>`: 1.000 kết nối đứng yên, 500 kết nối vào ra mỗi khoảng 20 giây, 40 tin chat/giây, khoảng 55 yêu cầu HTTP/giây (đọc, đăng, vote, tìm kiếm, tải ảnh).

| | 0–15 phút | 15–30 | 30–45 | 45–62 |
|---|---|---|---|---|
| Yêu cầu HTTP | 50.183 | 50.034 | 50.038 | 55.669 |
| HTTP p50 / p95 (trung vị các khoảng 10 giây) | 2,7 / 9,6 ms | 2,5 / 9,3 | 2,2 / 8,6 | 2,2 / 8,5 |
| CPU API | 0,23 nhân | 0,22 | 0,19 | 0,19 |
| Kết nối PostgreSQL (tối đa) | 20 | 21 | 21 | 21 |
| RAM cuối đoạn | 154 MB | 197 MB | 198 MB | 198 MB |

- **Chat:** 148.000/148.000 tin được xác nhận, 14.800.000/14.800.000 khung tới nơi, p95 10,3 ms, tối đa 239 ms. 0 kết nối bị đóng.
- **HTTP:** 205.924 yêu cầu, 0 lỗi 5xx, 0 lỗi 401. 88 lần 403 khi vote và 20 lần 429 khi đăng là quy tắc nghiệp vụ và giới hạn tần suất.
- **Không thấy rò rỉ kết nối:** fd dao động 1.517–1.535 suốt bài, về 30 sau khi ngắt tải; outbox không dồn (≤ 66). Log máy chủ (mức warn) trống.
- **RAM:** tăng theo bậc trong 23 phút đầu, đứng yên ở 197–198 MB suốt 38 phút cuối; đỉnh 233 MB.
- **Database** tăng 37 → 379 MB trong một giờ ở mức ghi này (148.000 tin chat, 3.700 câu hỏi, 5.900 câu trả lời).

### RAM: bộ cấp phát giữ lại sau khi xử lý ảnh
Bậc tăng trùng với lúc có ảnh lớn. Chạy cùng loạt ảnh hai vòng, RAM còn lại sau khi nghỉ:

| | Sau vòng 1 | Sau vòng 2 | Đỉnh |
|---|---|---|---|
| Mặc định | 97 MB | 132 MB | 252 MB |
| `MALLOC_ARENA_MAX=2` | 75 MB | 83 MB | 200 MB |

Thời gian xử lý ảnh không đổi đáng kể (chênh ≤ 3%). Đề xuất đặt biến này trong unit systemd ở giai đoạn triển khai. Mới thử với tải ảnh, chưa chạy bền một giờ với biến này. Cả hai cách đều dưới `MemoryMax=512M`.

## 3. Lần chạy bền đầu tiên không hợp lệ
Sau khoảng 15 phút, tác vụ đồng bộ hỏi LMS giả về các tài khoản đo tải; LMS giả trả "không tìm thấy" nên tài khoản bị khóa dần và tải về 0. Đã đặt thời điểm đồng bộ của dữ liệu đo ra ngoài khoảng chạy (`bench/seed_ws.sql`). **Vì vậy lần chạy bền này không bao gồm tải của đồng bộ LMS.**

## 4. Chưa đo
Qua Caddy/TLS, trên VPS thật cùng LMS, PG 17, bài chạy nhiều ngày, đồng bộ LMS dưới tải.
