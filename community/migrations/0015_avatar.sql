-- Ảnh đại diện: số thứ tự trong bộ 24 ảnh dựng sẵn đi kèm giao diện (không nhận ảnh tải lên). NULL = chữ tắt tên.
-- Đồng bộ LMS không ghi cột này.
ALTER TABLE users ADD COLUMN avatar smallint CHECK (avatar BETWEEN 1 AND 24);
