-- Chạy bằng community_owner SAU migration, trong database đích.
GRANT USAGE ON SCHEMA public TO community_app, community_worker;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO community_app, community_worker;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO community_app, community_worker;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO community_app, community_worker;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO community_app, community_worker;

-- Role tìm kiếm: chỉ đọc, chỉ các bảng/cột cần thiết (không có quyền ghi, không đọc sessions/idempotency/outbox/…).
GRANT USAGE ON SCHEMA public TO community_search;
GRANT SELECT ON questions, answers, topics, posts, memberships, user_sanctions, tags, question_tags TO community_search;
GRANT SELECT (id, display_name, status) ON users TO community_search;
-- Kiểm quyền lúc phát sự kiện realtime (Phase 4 T2): chỉ role ứng dụng.
GRANT EXECUTE ON FUNCTION chat_audience(uuid, bytea[], integer) TO community_app;
-- Kết quả quét chỉ do trình quét ghi; API chỉ được gắn/gỡ tệp.
REVOKE UPDATE ON attachments FROM community_app;
GRANT UPDATE (target_kind, target_id, detached, purge_after) ON attachments TO community_app;
-- Trình quét virus (D11): không đọc được tên tệp, người dùng, bài viết hay phiên.
GRANT USAGE ON SCHEMA public TO community_scan;
GRANT SELECT (id, kind, scan, scanned_at, scan_attempts, created_at, file_gone), UPDATE (scan, scan_detail, scanned_at, scan_attempts) ON attachments TO community_scan;
GRANT INSERT (event_type, payload), SELECT (id) ON outbox TO community_scan;
-- Bảng phiên bản migration: chỉ community_owner được ghi; API chỉ đọc để kiểm tra lúc khởi động.
REVOKE INSERT, UPDATE, DELETE ON _sqlx_migrations FROM community_app, community_worker;
-- Bảng phiên bản migration: chỉ community_owner được ghi; API chỉ đọc để kiểm tra lúc khởi động.
REVOKE INSERT, UPDATE, DELETE ON _sqlx_migrations FROM community_app, community_worker;
-- Ảnh đại diện từ LMS (ADR-028). Bảng tạm chỉ hàm của community_owner đụng tới.
REVOKE ALL ON lms_avatars FROM community_app, community_worker;
-- Máy cập nhật từ bản trước 0016 chưa có role này cho tới khi chạy enable-avatar.sh.
DO $$ BEGIN
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'community_avatar') THEN
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO community_avatar', current_database());
    GRANT USAGE ON SCHEMA public TO community_avatar;
    GRANT EXECUTE ON FUNCTION lms_avatar_get(uuid), lms_avatar_set(uuid, smallint), lms_unread(uuid) TO community_avatar;
  END IF;
END $$;
