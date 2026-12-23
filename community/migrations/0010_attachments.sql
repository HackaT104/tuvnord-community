-- Phase 4 T6: tệp đính kèm. Nội dung tệp nằm trên đĩa (UPLOAD_DIR/<2 ký tự cuối của id>/<id>), bảng chỉ giữ thông tin.
CREATE TABLE attachments (
  id           uuid PRIMARY KEY,
  community_id uuid NOT NULL REFERENCES communities(id),
  uploader_id  uuid NOT NULL REFERENCES users(id),
  kind         text NOT NULL CHECK (kind IN ('image','pdf')),
  mime         text NOT NULL CHECK (mime IN ('image/png','image/jpeg','image/gif','application/pdf')),
  name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 160),
  size_bytes   integer NOT NULL CHECK (size_bytes > 0),
  width        integer,
  height       integer,
  sha256       bytea NOT NULL,
  -- Nội dung chứa tệp (chat dùng uid của tin). NULL = vừa tải lên, chưa đăng.
  target_kind  text CHECK (target_kind IN ('question','answer','post','chat_message')),
  target_id    uuid,
  -- Tác giả đã sửa bài và bỏ tệp ra: chỉ người tải lên và quản trị xem được cho tới khi dọn.
  detached     boolean NOT NULL DEFAULT false,
  -- Tới giờ này thì worker xóa cả hàng lẫn tệp. NULL = đang dùng.
  purge_after  timestamptz DEFAULT now() + interval '24 hours',
  created_at   timestamptz NOT NULL DEFAULT now(),
  CHECK ((target_kind IS NULL) = (target_id IS NULL)),
  CHECK (target_id IS NOT NULL OR purge_after IS NOT NULL)
);
CREATE INDEX attachments_target_idx   ON attachments (target_kind, target_id) WHERE target_id IS NOT NULL;
CREATE INDEX attachments_uploader_idx ON attachments (uploader_id);
CREATE INDEX attachments_purge_idx    ON attachments (purge_after) WHERE purge_after IS NOT NULL;

ALTER TABLE attachments ENABLE ROW LEVEL SECURITY;
ALTER TABLE attachments FORCE ROW LEVEL SECURITY;
-- Của mình (để tính hạn mức), hoặc đã gắn vào nội dung thuộc cộng đồng của mình. Tệp trong chat theo quyền của kênh.
-- Trạng thái nội dung (ẩn, xóa, chờ duyệt) do service kiểm, như với chính nội dung đó.
CREATE POLICY read_own_or_linked ON attachments FOR SELECT USING (
  uploader_id = app_user_id()
  OR (target_id IS NOT NULL AND community_id = ANY ((SELECT visible_communities())::uuid[])
      AND (target_kind <> 'chat_message' OR EXISTS (SELECT 1 FROM chat_messages m WHERE m.uid = target_id))));
CREATE POLICY own_insert ON attachments FOR INSERT WITH CHECK (
  uploader_id = app_user_id() AND target_id IS NULL AND community_id = ANY ((SELECT writable_communities())::uuid[]));
CREATE POLICY member_update ON attachments FOR UPDATE
  USING (community_id = ANY ((SELECT writable_communities())::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]));
CREATE POLICY own_delete ON attachments FOR DELETE USING (uploader_id = app_user_id() AND target_id IS NULL);
