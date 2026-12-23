-- S7: moderation.
-- Hành động của hệ thống (tự động ẩn khi đủ báo cáo) không có người thực hiện.
ALTER TABLE modlog ALTER COLUMN actor_id DROP NOT NULL;
ALTER TABLE modlog DROP CONSTRAINT modlog_kind_check;
ALTER TABLE modlog ADD CONSTRAINT modlog_kind_check CHECK (kind IN ('remove','restore','lock','unlock','pin','unpin','hide','approve','reject',
  'silence','suspend','unsanction','close','reopen','move','role_change','dismiss','setting_change'));
-- Topic cũng có thể bị ẩn (khác removed: còn khôi phục được, tác giả và staff vẫn thấy).
ALTER TABLE topics DROP CONSTRAINT topics_status_check;
ALTER TABLE topics ADD CONSTRAINT topics_status_check CHECK (status IN ('open','closed','archived','pending','hidden','removed','deleted'));
-- Trạng thái công khai trước khi bị ẩn/gỡ để khôi phục đúng (câu hỏi/topic có nhiều trạng thái công khai).
ALTER TABLE questions ADD COLUMN status_before text;
ALTER TABLE topics ADD COLUMN status_before text;
-- Quy tắc "người mới" mặc định TẮT (0); bật theo từng community.
ALTER TABLE communities ALTER COLUMN newcomer_premod_posts SET DEFAULT 0;
UPDATE communities SET newcomer_premod_posts = 0;
CREATE INDEX modlog_community_id_idx ON modlog (community_id, id DESC);
CREATE INDEX sanctions_active_idx ON user_sanctions (community_id, user_id) WHERE revoked_at IS NULL;
