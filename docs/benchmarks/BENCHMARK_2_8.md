# BENCHMARK 2.8 — RLS và FTS trên dữ liệu giả

**Môi trường:** container 4 vCPU, PostgreSQL **16.15** cấu hình **mặc định** (shared_buffers 128 MB), cùng máy với client; **không** phải VPS thật (Broadwell/QEMU, RAM chung với LMS) nên số tuyệt đối **không** ngoại suy được cho production. Chỉ so sánh tương đối trong cùng lần chạy.
**Dữ liệu (giả, `bench/seed.sql`):** 50 community (1 global chứa ~40% câu hỏi, 49 course ~1,2k câu/ community), 5.000 user (mỗi người ở global + 3 course = 20.000 membership), **100.000 câu hỏi**, từ vựng tiếng Việt 70 từ ngẫu nhiên (đồng đều ⇒ **truy vấn rộng hơn thực tế**). Chưa có answers/posts.
**Phương pháp:** `bench/run.sh`, 200 lần/kịch bản, user và community ngẫu nhiên (cùng seed cho mọi role), plpgsql `EXECUTE` (có tính planning, không prepared), đo bằng `clock_timestamp()` phía server (không gồm mạng/serialization). So `community_app` (RLS) với `community_worker` (BYPASSRLS, lọc `community_id` tường minh).

| Kịch bản | Không RLS (worker) p50 / p95 | RLS (app) p50 / p95 |
|---|---|---|
| Danh sách 20 câu mới nhất của 1 community | 0,05 / 0,08 ms | 0,12 / 0,17 ms |
| FTS 4 từ, trong 1 community | 11,6 / 29,7 ms | 5,4 / 55,7 ms |
| FTS 4 từ, mọi community nhìn thấy | 29,6 / 31,8 ms | **66,6 / 67,8 ms** |
| FTS 7 từ, mọi community nhìn thấy | 24,7 / 25,2 ms | **69,2 / 71,8 ms** (thêm lọc tường minh + RLS: 58,3 / 59,7) |
| Gợi ý trùng (trigram, 1 community) | 47,1 / 108,8 ms | 12,5 / 282,4 ms |

## Kết luận có bằng chứng
1. **RLS thêm chi phí nhỏ cho truy vấn có chỉ mục tốt** (danh sách: +0,07 ms).
2. **FTS xuyên community dưới RLS chậm ≈ 2,3–2,8× so với bypass**: `EXPLAIN` cho thấy kế hoạch chuyển sang **Seq Scan** (bỏ chỉ mục GIN) khi có điều kiện RLS dạng `ANY(InitPlan)`. Thêm lọc tường minh `community_id = ANY($2)` **không** khôi phục kế hoạch cũ (58 ms).
3. Policy `FOR ALL` của `community_write` cộng thêm một nhánh OR vào điều kiện SELECT (permissive policy OR với nhau). Tách thành INSERT/UPDATE/DELETE làm điều kiện gọn hơn nhưng **không cải thiện thời gian** (76 ms, 1 lần đo; chưa áp vào migration).
4. Các số p95 của "trong 1 community"/trigram bị chi phối bởi community global (40k dòng) so với course (~1,2k dòng): phân bố hai đỉnh, không phải nhiễu. Chênh lệch p50 giữa worker/app ở các dòng này **không** do RLS (kế hoạch/lựa chọn khác nhau theo thống kê và cache), cần đo lại tách riêng trước khi kết luận.

## Giới hạn
Từ vựng đồng đều làm truy vấn khớp 10–22% số dòng (thực tế sẽ chọn lọc hơn); chưa có answers/posts; PG 16 không phải 17; cấu hình mặc định; một client; không đo đồng thời; chưa đo ghi. Chưa thử: `pg_trgm` với `similarity_threshold` khác, GIN `fastupdate`, bảng phụ `search_scope`, phân vùng, hàm SECURITY DEFINER cho tìm kiếm.

## Quyết định đề xuất (chờ bạn)
- Với quy mô khoảng 100k câu hỏi, tìm kiếm toàn cục dưới RLS ≈ 70 ms/truy vấn (không gồm mạng) là **chấp nhận được về mặt chức năng**, nhưng tiêu tốn ≈ 2,5× CPU so với phương án bypass.
- Mặc định tìm kiếm **trong phạm vi một community** (UI đã đề xuất vậy); tìm kiếm toàn cục là tùy chọn.
- Nếu cần nhanh hơn: thử nghiệm phương án tìm kiếm chạy bằng role worker với lọc `community_id` do policy ứng dụng tính (đánh đổi: bỏ lớp RLS cho đúng đường truy vấn này, cần ADR riêng và test cô lập).
