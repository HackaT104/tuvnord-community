-- Database của LMS GIẢ. Bảng nền chỉ để có cái mà view đọc; không mô phỏng lược đồ LMS thật.
CREATE SCHEMA fake_lms;
CREATE TABLE fake_lms.organizations (id text PRIMARY KEY, name text NOT NULL);
CREATE TABLE fake_lms.courses (
  id text PRIMARY KEY,
  name text NOT NULL,
  published boolean NOT NULL DEFAULT true,
  thumbnail_path text
);
CREATE TABLE fake_lms.thumbnails (path text PRIMARY KEY, bytes bytea NOT NULL);
CREATE TABLE fake_lms.accounts (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  login text NOT NULL UNIQUE,
  password text NOT NULL CHECK (length(password) >= 16), -- tài khoản thử, mật khẩu ngẫu nhiên
  full_name text,
  role text NOT NULL,
  is_active boolean NOT NULL DEFAULT true,
  organization_id text REFERENCES fake_lms.organizations
);
CREATE TABLE fake_lms.enrollments (
  account_id uuid NOT NULL REFERENCES fake_lms.accounts ON DELETE CASCADE,
  course_id text NOT NULL REFERENCES fake_lms.courses,
  role text NOT NULL,
  active boolean NOT NULL,
  PRIMARY KEY (account_id, course_id)
);
CREATE SCHEMA community_export;
CREATE VIEW community_export.users AS
  SELECT a.id AS lms_user_id, a.full_name AS display_name, a.role, a.is_active, o.id AS org_id, o.name AS org_name
  FROM fake_lms.accounts a LEFT JOIN fake_lms.organizations o ON o.id = a.organization_id;
CREATE VIEW community_export.enrollments AS
  SELECT e.account_id AS lms_user_id, c.id AS course_id, c.name AS course_name, e.role, e.active
  FROM fake_lms.enrollments e JOIN fake_lms.courses c ON c.id = e.course_id;
