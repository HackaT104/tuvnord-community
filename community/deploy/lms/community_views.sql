-- Hai view cho Community, theo cấu trúc bảng LMS ngày 2026-12-23. Chạy trong database của LMS, bằng role sở hữu các bảng,
-- TRƯỚC community_export.sql. Chạy lại vô hại. Không sửa bảng nào.
CREATE SCHEMA IF NOT EXISTS community_export;

-- Không lọc người bị khóa: Community cần phân biệt "bị khóa" với "không còn trong LMS".
CREATE OR REPLACE VIEW community_export.users WITH (security_invoker = false) AS
  SELECT p.id AS lms_user_id, p.full_name AS display_name, p.role::text AS role, p.is_active,
         o.id::text AS org_id, o.name AS org_name
  FROM public.profiles p LEFT JOIN public.organizations o ON o.id = p.organization_id;

-- Trạng thái liệt kê rõ: LMS thêm trạng thái mới thì người đó chỉ được đọc cho tới khi có người quyết định.
CREATE OR REPLACE VIEW community_export.enrollments WITH (security_invoker = false) AS
  SELECT e.user_id AS lms_user_id, c.id::text AS course_id, c.title AS course_name, 'learner' AS role,
         e.status::text IN ('active', 'completed') AS active
  FROM public.enrollments e JOIN public.courses c ON c.id = e.course_id
  UNION ALL
  SELECT c.instructor_id, c.id::text, c.title, 'instructor', true
  FROM public.courses c
  WHERE c.instructor_id IS NOT NULL AND c.status::text <> 'draft';
