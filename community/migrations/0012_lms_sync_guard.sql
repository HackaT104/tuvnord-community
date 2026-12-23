-- Đồng bộ LMS: lần hỏi gần nhất, kể cả khi không áp dụng được kết quả (LMS lỗi, hoặc việc khóa đang bị tạm dừng).
-- Thiếu cột này thì những người chưa xử lý được luôn đứng đầu hàng và chặn lượt của người khác.
ALTER TABLE users ADD COLUMN last_sync_attempt_at timestamptz;
