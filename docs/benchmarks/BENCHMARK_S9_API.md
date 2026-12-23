# Benchmark S9 — API qua HTTP thật trên dữ liệu giả quy mô thực

**Cách đo (tái lập được):** `community/bench/reset_db.sh` (tạo DB từ migration 0001–0005) → `psql -f community/bench/seed_s9.sql` (≈ 3 phút) → chạy `target/release/community-api` (bản **release**) → `node community/bench/load.mjs <base> <concurrency> <giây> [kịch bản…]`. Phiên giả cho 3.000 user, 60 người đầu là moderator. Mọi dữ liệu là **giả**.

**Dữ liệu:** 20.000 user · 150 community · 100.000 membership · 200.000 câu hỏi · 500.000 câu trả lời · 300.000 bình luận · 15.000 topic · 150.000 post · 600.000 thông báo · 3.000 review item · 50.000 dòng modlog (DB ≈ 1,7 GB).

**Máy đo:** container 4 vCPU / 16 GB RAM, PostgreSQL **16.15** (không phải 17), `shared_buffers=128MB` mặc định, **API, PG và bộ sinh tải cùng một máy** (tải sinh ra ăn CPU của chính hệ thống ⇒ số đo bi quan hơn một VPS chỉ chạy API+PG, nhưng không có mạng/TLS/Caddy ⇒ lạc quan ở chỗ đó). Không có CDN, không TLS. Mỗi kịch bản = 1 request (không gồm render frontend).

**Hỗn hợp tải đọc** (trọng số): danh sách câu hỏi 20, chi tiết câu hỏi 15, trả lời 15, unread-count 10, tìm kiếm 13 (4 loại), gợi ý trùng 3, …; hàng đợi mod 1, modlog 1.

## 1. Độ trễ (ms) theo mức đồng thời — p50 / p95

| Endpoint | 1 client | 16 client | 64 client |
|---|---|---|---|
| GET /api/me | 1,8 / 2,2 | 3,1 / 18 | 5,1 / 37 |
| GET /api/communities | 2,6 / 6,1 | 8,2 / 22 | 7,1 / 83 |
| GET danh sách câu hỏi (trang 1) | 4,2 / 7,1 | 12 / 27 | 12 / 74 |
| GET danh sách (trang 2, cursor) | 4,4 / 8,5 | 12 / 27 | 12 / 100 |
| GET danh sách lọc `?tag=` | 13 / 25 | 37 / 83 | 42 / 103 |
| GET chi tiết câu hỏi | 3,4 / 7,1 | 9,9 / 26 | 10,5 / 83 |
| GET câu trả lời | 3,5 / 7,5 | 9,9 / 28 | 11 / 63 |
| GET topics / posts | 4,8 / 10 · 4,3 / 8,5 | 12 / 32 · 10 / 23 | 14 / 90 · 12 / 63 |
| GET unread-count | 3,5 / 6,3 | 9,3 / 26 | 10 / 63 |
| GET notifications | 5,0 / 8,6 | 12,5 / 24 | 12 / 100 |
| GET modlog (mod) | 6,9 / 7,1 | 11 / 31 | 13 / 47 |
| GET review-queue (mod, 50 mục) | 49 / 60 | 158 / 235 | 146 / 342 |
| **Tìm kiếm — từ phổ biến** (1 community) | 142 / 216 | **679 / 949** | **2305 / 2677** |
| **Tìm kiếm — từ phổ biến** (mọi community) | 146 / 227 | 677 / 933 | 2252 / 2568 |
| Tìm kiếm — từ hiếm (1 community) | 17,5 / 41 | 422 / 573 | 2012 / 2412 |
| Tìm kiếm — từ hiếm (mọi community) | 11 / 40 | 391 / 585 | 2018 / 2408 |
| **Gợi ý câu hỏi tương tự** | 71 / 88 | 552 / 731 | 2129 / 2504 |

(p99 và max trong `community/bench/` khi chạy lại; 64 client: 19/620 yêu cầu tìm kiếm/gợi ý (≈ 3 %) bị **503** do cơ chế bảo vệ quá tải mới; khi 64 client chỉ tìm kiếm: 93/378 (25 %) — xem §3.)

## 2. Thông lượng và tài nguyên

| | Kết quả |
|---|---|
| Đọc **không** gồm tìm kiếm, 64 client, 15 s | **1.107 req/s**, p50 ≈ 57 ms, p95 ≈ 80 ms, p99 ≈ 90 ms, 0 lỗi |
| Hỗn hợp có tìm kiếm (16 / 64 client) | 112 / 123 req/s — **tìm kiếm chiếm gần hết CPU** và kéo cả các endpoint khác (p95 danh sách 27 → 74 ms) |
| Tìm kiếm từ phổ biến, năng lực | ≈ **26 truy vấn/s** bão hòa (4 vCPU chia với PG và bộ sinh tải) |
| RAM tiến trình API | RSS 35 MB lúc nghỉ, **đỉnh 52 MB** ở 64 client |
| RAM PostgreSQL (Pss, tổng các tiến trình) | ≈ **400 MB** dưới tải (shared_buffers 128 MB) |
| Ghi (8 client, mỗi loại riêng, p50 / p95) | tạo câu hỏi 11 / 19 · trả lời 13 / 21 · bình luận 9 / 16 · vote 11 / 21 · báo cáo 8 / 15 — **≈ 600–950 ghi/s** trên 700k+ dòng có 2 GIN/ bảng |
| Hàng đợi sự kiện (outbox) | trước: **≈ 50 sự kiện/s** (100 sự kiện/2 s) ⇒ 15.000 sự kiện tồn đọng sau burst ghi; sau khi sửa: **≈ 450 sự kiện/s** (xử lý liên tục khi lô đầy) |

Rate limit hoạt động đúng khi đo ghi: 10 bài/giờ/user ⇒ khi chạy ghi lâu trên 600 user, các yêu cầu vượt hạn mức nhận **429**, không ảnh hưởng người khác (đã `TRUNCATE rate_limits` giữa các lượt để đo từng loại).

## 3. Phát hiện và thay đổi do số đo (đã làm, có test)
1. **Quá tải tìm kiếm** — từ khóa phổ biến ≈ 140 ms CPU/truy vấn; ở 64 người dùng đồng thời mọi tìm kiếm xếp hàng ≈ 2,3 s và **kéo chậm cả hệ thống**. Sửa: `acquire_timeout` (3 s pool chính, 2 s pool tìm kiếm) + `statement_timeout` (10 s / 3 s / 30 s worker) ⇒ quá tải trả **503** nhanh thay vì treo tới hết timeout 30 s của request; lỗi PG `57014` và `PoolTimedOut` được ánh xạ thành 503 (trước đó là 500). Test: `overload_returns_503_not_500_and_recovers`, `statement_timeout_maps_to_503` (cả hai **fail** khi phá mapper — đã thử).
2. **Dispatcher outbox bị chặn ở 50 sự kiện/s** (lô 100 mỗi 2 s) ⇒ sau 4.000 câu hỏi + 3.500 câu trả lời mới, thông báo trễ hàng phút. Sửa: chạy liên tục khi lô đầy. *Phần vòng lặp trong `main.rs` chưa có test riêng* (logic từng lô đã có test ở S6); số 450/s là đo thủ công.

## 4. Chưa tốt / chưa sửa (nói thẳng)
- **Từ phổ biến vẫn đắt**: 140 ms ở 1 client, 0,7 s ở 16. Dữ liệu giả có **từ vựng chỉ 64 từ** nên mọi từ khớp ≈ 15–50 % dòng — trường hợp xấu nhất; tiếng Việt thật có phân bố Zipf nên số thực tế dự kiến tốt hơn, **nhưng chưa đo trên văn bản thật** (cấm dùng dữ liệu thật). Từ hiếm (`thuatngu…`) 11–17 ms ở 1 client.
- **Năng lực tìm kiếm ≈ 26 truy vấn/s (từ phổ biến)** trên 4 vCPU dùng chung. Rate limit 60 tìm kiếm/phút/user không giới hạn *tổng*: ~30 người cùng tìm liên tục đã bão hòa. Cần giới hạn đồng thời tổng hoặc cache kết quả cho truy vấn phổ biến (chưa làm).
- **review-queue** là N+1 (≈ 4 truy vấn/mục × 50 mục): 49 ms / 1 client, 150–340 ms dưới tải. Trang chỉ dành cho staff nên ưu tiên thấp; chưa tối ưu.
- `questions?tag=` chậm gấp ~3 lần danh sách thường (13 ms). *Đính chính (Phase 4 T0):* EXPLAIN cho thấy truy vấn đã đi theo `questions_list_idx` (3,9 ms cache nóng, tag thưa nhất); chưa thấy lý do thêm index.
- PG 16 chứ không phải 17; không có `pg_stat_statements`; không đo `autovacuum`/bloat sau ghi nhiều; không đo kết nối WebSocket (chưa có chat); không đo backup/restore; không có số của **VPS thật** (RAM VPS vẫn chưa biết).
- Bộ sinh tải đơn luồng Node trên cùng máy; số ở 64 client có thể bị giới hạn bởi chính nó. Không có kiểm thử soak (≥ 1 giờ) ⇒ chưa biết rò rỉ chậm.
- p99/max lấy từ một lượt chạy ngắn (15–30 s) cho mỗi mức; độ biến thiên giữa các lần chạy chưa được đo (chạy lại cùng cấu hình cho p50 lệch ≈ 10–20 %).

---
## Bổ sung Phase 4 T0 — đính chính và đo lại quá tải tìm kiếm
**Đính chính:** bộ sinh tải S9 tính cả phản hồi **503** (trả rất nhanh) vào phân vị của lệnh đọc; số tìm kiếm 64 client ở trên vì vậy lẫn ≈ 3 % phản hồi 503. Từ T0 `load.mjs` chỉ tính 2xx và lùi 500 ms sau 503.

**A/B cổng đồng thời tìm kiếm** (64 client, 20 s, chỉ từ phổ biến, DB seed lại, cùng máy, release):

| | Có cổng (8) | Không cổng |
|---|---|---|
| Chỉ tìm kiếm: thành công | ≈ 22/s | ≈ 22/s |
| Chỉ tìm kiếm: p50 / p95 (thành công) | **0,37 / 0,52 s** | 2,4 / 2,8 s |
| Hỗn hợp: đọc thường thành công | ≈ 236/s | ≈ 54/s |
| Hỗn hợp: danh sách p50 / p95 | 22 / 52 ms | 16 / 56 ms |
| Hỗn hợp: tìm kiếm p50 | 0,42 s | 2,4 s |

Đổi lại: ở mức tải cực đoan này (64 client không nghỉ, lùi 500 ms) phần lớn (≈ 70–85 %) lượt tìm kiếm nhận 503. Cổng **không tăng năng lực**, chỉ giữ phần được phục vụ ở độ trễ thấp. Mỗi cấu hình chạy một lượt; giá trị 8 chưa được dò tối ưu.
