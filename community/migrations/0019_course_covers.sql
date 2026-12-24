-- Ảnh bìa khóa học chép từ LMS (ADR-030). Nằm trong database để đi cùng sao lưu, khôi phục và quay lui; mỗi khóa một ảnh.
-- Ghép theo mã khóa ở LMS chứ không theo communities.id: ảnh có thể tới trước khi người đầu tiên của khóa vào Community.
CREATE TABLE course_covers (
  lms_ref     text PRIMARY KEY,
  hash        text NOT NULL CHECK (hash ~ '^[0-9a-f]{64}$'),
  mime        text NOT NULL CHECK (mime IN ('image/webp','image/jpeg','image/png')),
  bytes       bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 4194304),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
-- Ảnh đã nén sẵn.
ALTER TABLE course_covers ALTER COLUMN bytes SET STORAGE EXTERNAL;
CREATE INDEX course_covers_hash_idx ON course_covers (hash);
