-- Phase 4 T1: chat REST. Đóng lỗ hổng cô lập phát hiện ở T0: channels, channel_members, chat_reactions, chat_read_cursors
-- chưa có RLS và `is_private` chưa được cưỡng chế ở DB. Các bảng chat chưa từng có dữ liệu (chưa có mã nào ghi vào).

-- ===== Cột bổ sung =============================================================
ALTER TABLE chat_topics ADD COLUMN created_by uuid NOT NULL REFERENCES users(id);
ALTER TABLE chat_topics ADD COLUMN last_message_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE chat_topics ADD CONSTRAINT chat_topics_channel_uq UNIQUE (id, channel_id, community_id);
CREATE INDEX chat_topics_channel_idx ON chat_topics (channel_id, last_message_id DESC);

-- `uid`: định danh công khai/kiểm duyệt (review_items.target_id là uuid). `id` bigint vẫn là cursor đơn điệu.
ALTER TABLE chat_messages ADD COLUMN uid uuid NOT NULL UNIQUE;
-- channel_id nhân bản xuống tin nhắn để policy không phải join; FK kép bảo đảm luôn khớp với topic.
ALTER TABLE chat_messages ADD COLUMN channel_id uuid NOT NULL;
ALTER TABLE chat_messages ADD CONSTRAINT chat_messages_topic_channel_fk
  FOREIGN KEY (topic_id, channel_id, community_id) REFERENCES chat_topics (id, channel_id, community_id) ON DELETE CASCADE;
ALTER TABLE chat_messages DROP CONSTRAINT chat_messages_status_check;
ALTER TABLE chat_messages ADD CONSTRAINT chat_messages_status_check CHECK (status IN ('visible','pending','hidden','removed','deleted'));
CREATE INDEX chat_messages_author_idx ON chat_messages (community_id, author_id);

-- Tắt tiếng cả channel (tắt tiếng topic nằm ở chat_read_cursors.muted).
CREATE TABLE chat_channel_prefs (
  user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  channel_id uuid NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
  muted      boolean NOT NULL DEFAULT false,
  PRIMARY KEY (user_id, channel_id)
);

-- ===== Hàm quyền ===============================================================
-- Channel người dùng hiện tại đọc được: thuộc community thấy được, và (công khai trong community, hoặc là thành viên
-- channel, hoặc là staff của community). channels/channel_members KHÔNG FORCE RLS để hàm DEFINER này đọc được.
CREATE FUNCTION visible_channels() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = public, pg_temp
  AS $$ SELECT coalesce(array_agg(c.id), '{}') FROM channels c
        WHERE c.community_id = ANY (visible_communities())
          AND (NOT c.is_private
               OR c.community_id = ANY (staff_communities(false))
               OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = c.id AND m.user_id = app_user_id())) $$;

CREATE FUNCTION admin_communities() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = public, pg_temp
  AS $$ SELECT coalesce(array_agg(community_id), '{}') FROM memberships
        WHERE user_id = app_user_id() AND role = 'admin' AND access = 'full' AND (valid_to IS NULL OR valid_to > now()) $$;

-- ===== RLS =====================================================================
ALTER TABLE channels ENABLE ROW LEVEL SECURITY;
CREATE POLICY channel_read   ON channels FOR SELECT USING (id = ANY ((SELECT visible_channels())::uuid[]));
CREATE POLICY admin_insert   ON channels FOR INSERT WITH CHECK (community_id = ANY ((SELECT admin_communities())::uuid[]));
CREATE POLICY admin_update   ON channels FOR UPDATE
  USING (community_id = ANY ((SELECT admin_communities())::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT admin_communities())::uuid[]));

-- Quản lý thành viên channel private chưa có tính năng ⇒ cố ý KHÔNG có policy ghi (không ai tự thêm mình được).
ALTER TABLE channel_members ENABLE ROW LEVEL SECURITY;
CREATE POLICY member_read ON channel_members FOR SELECT USING (user_id = app_user_id());

DROP POLICY community_read  ON chat_topics;
DROP POLICY community_write ON chat_topics;
CREATE POLICY channel_read ON chat_topics FOR SELECT USING (channel_id = ANY ((SELECT visible_channels())::uuid[]));
CREATE POLICY member_insert ON chat_topics FOR INSERT WITH CHECK (
  community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[])
  AND created_by = app_user_id());
CREATE POLICY member_update ON chat_topics FOR UPDATE
  USING (community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[]));

DROP POLICY community_read  ON chat_messages;
DROP POLICY community_write ON chat_messages;
CREATE POLICY channel_read ON chat_messages FOR SELECT USING (channel_id = ANY ((SELECT visible_channels())::uuid[]));
CREATE POLICY author_insert ON chat_messages FOR INSERT WITH CHECK (
  community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[])
  AND author_id = app_user_id());
-- UPDATE không giới hạn theo tác giả: tự ẩn khi đủ báo cáo chạy bằng quyền người báo cáo. Quyền sửa/gỡ kiểm ở service.
CREATE POLICY member_update ON chat_messages FOR UPDATE
  USING (community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]) AND channel_id = ANY ((SELECT visible_channels())::uuid[]));

ALTER TABLE chat_reactions ENABLE ROW LEVEL SECURITY;
ALTER TABLE chat_reactions FORCE ROW LEVEL SECURITY;
CREATE POLICY message_read ON chat_reactions FOR SELECT USING (EXISTS (SELECT 1 FROM chat_messages m WHERE m.id = message_id));
CREATE POLICY own_insert ON chat_reactions FOR INSERT WITH CHECK (user_id = app_user_id()
  AND EXISTS (SELECT 1 FROM chat_messages m WHERE m.id = message_id AND m.community_id = ANY ((SELECT writable_communities())::uuid[])));
CREATE POLICY own_delete ON chat_reactions FOR DELETE USING (user_id = app_user_id());

ALTER TABLE chat_read_cursors ENABLE ROW LEVEL SECURITY;
ALTER TABLE chat_read_cursors FORCE ROW LEVEL SECURITY;
CREATE POLICY own_rows ON chat_read_cursors FOR ALL USING (user_id = app_user_id())
  WITH CHECK (user_id = app_user_id() AND EXISTS (SELECT 1 FROM chat_topics t WHERE t.id = topic_id));

ALTER TABLE chat_channel_prefs ENABLE ROW LEVEL SECURITY;
ALTER TABLE chat_channel_prefs FORCE ROW LEVEL SECURITY;
CREATE POLICY own_rows ON chat_channel_prefs FOR ALL USING (user_id = app_user_id())
  WITH CHECK (user_id = app_user_id() AND channel_id = ANY ((SELECT visible_channels())::uuid[]));

-- ===== Channel mặc định #chung =================================================
CREATE FUNCTION create_default_channel() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
  SET search_path = public, pg_temp AS $$
BEGIN
  INSERT INTO channels(id, community_id, slug, name) VALUES (gen_random_uuid(), NEW.id, 'chung', 'Chung') ON CONFLICT DO NOTHING;
  RETURN NEW;
END $$;
CREATE TRIGGER communities_default_channel AFTER INSERT ON communities FOR EACH ROW EXECUTE FUNCTION create_default_channel();
INSERT INTO channels(id, community_id, slug, name) SELECT gen_random_uuid(), id, 'chung', 'Chung' FROM communities ON CONFLICT DO NOTHING;
