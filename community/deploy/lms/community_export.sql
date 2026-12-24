-- Chạy trong DATABASE CỦA LMS, bởi người phụ trách LMS, SAU khi đã tạo hai view community_export.users và
-- community_export.enrollments (cột và ý nghĩa: docs/LMS_INTEGRATION.md). Chạy lại vô hại. Không sửa bảng nào của LMS.
CREATE SCHEMA IF NOT EXISTS community_export;
REVOKE ALL ON SCHEMA community_export FROM PUBLIC;

-- LMS ghi, Community chỉ đọc. Lưu SHA-256 của mã, không lưu mã.
CREATE TABLE IF NOT EXISTS community_export.sso_codes (
  code_hash    bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
  lms_user_id  uuid NOT NULL,
  challenge    text NOT NULL,
  expires_at   timestamptz NOT NULL DEFAULT now() + interval '60 seconds'
);

-- Mật khẩu đặt riêng: ALTER ROLE community_reader PASSWORD '...'
DO $$ BEGIN
  CREATE ROLE community_reader;
EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
END $$;
DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'community_reader' AND rolcanlogin AND rolconnlimit = 4) THEN
    -- Không nhắc tới SUPERUSER/BYPASSRLS: role mới vốn không có, và ở Supabase `postgres` không phải superuser nên nhắc tới là lỗi.
    ALTER ROLE community_reader LOGIN CONNECTION LIMIT 4;
  END IF;
END $$;
GRANT USAGE ON SCHEMA community_export TO community_reader;
GRANT SELECT ON community_export.users, community_export.enrollments, community_export.sso_codes TO community_reader;

-- Cầu đăng nhập community-sso: chỉ thêm và dọn mã đăng nhập, không đọc được người dùng hay ghi danh.
-- Mật khẩu đặt riêng: ALTER ROLE community_sso PASSWORD '...'
DO $$ BEGIN
  CREATE ROLE community_sso;
EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
END $$;
DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'community_sso' AND rolcanlogin AND rolconnlimit = 4) THEN
    ALTER ROLE community_sso LOGIN CONNECTION LIMIT 4;
  END IF;
END $$;
GRANT USAGE ON SCHEMA community_export TO community_sso;
GRANT INSERT, DELETE, SELECT (expires_at) ON community_export.sso_codes TO community_sso;
