# Benchmark S5 — Tìm kiếm qua API thật (đo lại theo PHASE3_PLAN)

**Cách đo:** `crates/api/tests/search_bench.rs` (`--ignored`, `--release`). Đi qua router thật (xác thực cookie + kiểm quyền + FTS + sinh snippet), in-process (không gồm mạng/TLS/Caddy), 1 client tuần tự, PG 16.15 cấu hình mặc định, cùng máy với test. Dữ liệu giả sinh bằng `generate_series`: **200k câu hỏi + 200k trả lời + 20k topic + 100k post, chia 2 community** (100k câu hỏi mỗi community). Mỗi dòng: 5 lần khởi động rồi n = 30 lần.

**Từ vựng nhân tạo:** nội dung lấy ngẫu nhiên từ 30 từ tiếng Việt ⇒ `kiem toan` xuất hiện trong ≈ 50 % mọi bản ghi (khớp ~100k dòng/community) — **trường hợp xấu nhất, cực đoan hơn dữ liệu thật**. `thuatngu123` khớp ≈ 1/800 câu hỏi (≈ 125 dòng/community) — gần với từ khóa thực tế.

## Kết quả (p50 / p95, ms)

| Truy vấn | Ban đầu (qua RLS, CTE tsquery) | Sau khi sửa (role search + cap + custom plan) |
|---|---|---|
| 1 community, `kiem toan` (phổ biến, ≈ 50 % dòng) | 1421 / 1535 | **296 / 340** |
| 1 community, `kiểm toán` (có dấu) | 1418 / 1729 | **289 / 320** |
| 1 community, từ hiếm `thuatngu123` | 215 / 250 | **15 / 22** |
| 1 community, 3 từ (phổ biến + hiếm) | 249 / 279 | **18 / 24** |
| Toàn cục (2 community), `kiem toan` | 2443 / 3113 | **469 / 506** |
| Toàn cục (2 community), từ hiếm | 293 / 335 | **6,7 / 9,1** |
| 1 community, chỉ bộ lọc `is:unanswered` | 257 / 289 | **66 / 75** |
| Gợi ý trùng lặp `kiem toan noi bo` | 787 / 962 | **2,9 / 4,1** |
| Gợi ý trùng lặp (từ hiếm) | 693 / 866 | **9,0 / 11,9** |

## Nguyên nhân đã chứng minh bằng EXPLAIN
1. **RLS làm planner bỏ index GIN của FTS** (`Seq Scan`, 150 ms cho từ hiếm trên 200k dòng): điều kiện policy là security barrier, toán tử `@@` không *leakproof* nên không được đẩy xuống thành index condition. Đây là lý do thật sau con số "2,5×" đo ở Phase 2 (khi dữ liệu nhỏ hơn).
2. **tsquery nằm trong CTE** ⇒ planner không ước lượng được độ chọn lọc, chọn Bitmap + sort toàn bộ 100k dòng (`external sort Disk: 71 MB`). Đưa biểu thức `plainto_tsquery(...)` vào trực tiếp + `persistent(false)` (plan theo giá trị thật) cho kế hoạch duyệt index theo thời gian và dừng sau 2000 ứng viên.
3. **Prepared statement có tên** có thể rơi vào generic plan sau 5 lần chạy; tắt cho truy vấn này.

## Đánh đổi (ADR-016)
- Truy vấn tìm kiếm chạy bằng role `community_search` (SELECT-only, cột giới hạn, **BYPASSRLS**) ⇒ **bỏ lớp RLS cho đúng đường này**; quyền được tính tường minh (membership còn hạn + user active + không bị suspend) và có test cô lập + mutation test.
- Mỗi nhánh chỉ xếp hạng **2000 ứng viên mới nhất** (`CANDIDATE_CAP`): với từ khóa khớp > 2000 bản ghi, kết quả thiên về nội dung mới; từ hiếm không bị ảnh hưởng.

## Giới hạn / chưa đo
- Từ phổ biến cực đoan vẫn ≈ 0,3 s (toàn cục ≈ 0,5 s): chi phí còn lại là xếp hạng 4 × 2000 ứng viên + giải mã tsvector. Cách giảm tiếp: hạ `CANDIDATE_CAP`, bỏ rank khi quá nhiều khớp, bảng phụ `search_scope` — chưa thử.
- Không đo đồng thời/tải; không gồm mạng; chưa có số trên PG 17; từ vựng nhân tạo; chưa đo ghi (tsvector sinh tự động + 2 GIN trên mỗi bảng nội dung làm chậm INSERT — cần đo ở S9).
- Gợi ý trùng lặp dùng `word_similarity ≥ 0,5` trên tiêu đề đã bỏ dấu; chỉ kiểm chứng bằng vài tiêu đề tiếng Việt (có/không dấu, thiếu dấu), chưa đo precision/recall.
