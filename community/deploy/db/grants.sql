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
