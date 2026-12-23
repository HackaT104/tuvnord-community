-- Phase 4 T5: reaction trong chat và thông báo khi được nhắc tên. `chat_reactions` chưa từng có dữ liệu (chưa có mã nào ghi vào).
-- Lưu mã, không lưu ký tự emoji (ký tự có nhiều cách mã hóa). Danh sách phải khớp services::chat::REACTIONS.
ALTER TABLE chat_reactions DROP CONSTRAINT chat_reactions_emoji_check;
ALTER TABLE chat_reactions ADD CONSTRAINT chat_reactions_emoji_check
  CHECK (emoji IN ('like','love','laugh','celebrate','thanks','eyes'));
ALTER TABLE chat_reactions ADD COLUMN created_at timestamptz NOT NULL DEFAULT now();

-- Chỉ tin đang công khai mới nhận reaction (tin chờ duyệt sẽ đổi id khi được duyệt).
DROP POLICY own_insert ON chat_reactions;
CREATE POLICY own_insert ON chat_reactions FOR INSERT WITH CHECK (user_id = app_user_id()
  AND EXISTS (SELECT 1 FROM chat_messages m WHERE m.id = message_id AND m.status = 'visible'
              AND m.community_id = ANY ((SELECT writable_communities())::uuid[])));

-- Tin chat gần nhất đã nhắc tên: đọc tới tin này trong chat thì thông báo tự thành đã đọc.
ALTER TABLE notifications ADD COLUMN chat_message_id bigint;
CREATE INDEX notifications_chat_unread_idx ON notifications (user_id, object_id) WHERE read_at IS NULL AND object_kind = 'chat_topic';
