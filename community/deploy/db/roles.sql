-- Chạy bằng superuser MỘT LẦN cho mỗi cluster (role là đối tượng cấp cluster). Mật khẩu đặt ngoài file này.
CREATE ROLE community_owner LOGIN NOSUPERUSER NOBYPASSRLS CREATEDB;   -- migration, sở hữu bảng
CREATE ROLE community_app    LOGIN NOSUPERUSER NOBYPASSRLS;            -- API runtime
CREATE ROLE community_worker LOGIN NOSUPERUSER BYPASSRLS;              -- tác vụ nền (quyền hẹp)
-- Chỉ dùng cho truy vấn tìm kiếm (SELECT-only, xem grants.sql). BYPASSRLS vì RLS khiến planner không dùng được index GIN của FTS
-- (toán tử @@ không leakproof) — đo được: 215 ms → seq scan trên 200k câu hỏi. Lọc quyền do service thực hiện tường minh trong truy vấn.
CREATE ROLE community_search LOGIN NOSUPERUSER BYPASSRLS;
-- Trình quét virus: xử lý tệp không tin cậy nên chỉ được đọc/ghi kết quả quét và báo sự kiện (xem grants.sql).
CREATE ROLE community_scan LOGIN NOSUPERUSER BYPASSRLS;
-- Ảnh đại diện và số chưa đọc cho LMS: chỉ gọi được ba hàm lms_avatar_get/lms_avatar_set/lms_unread, không đọc hay ghi thẳng bảng nào (xem grants.sql).
CREATE ROLE community_avatar LOGIN NOSUPERUSER NOBYPASSRLS;
