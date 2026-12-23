-- S6: thông báo idempotent + gộp + RLS theo chủ sở hữu.
-- event_id = outbox.id đã sinh ra thông báo: worker chết giữa chừng rồi chạy lại không tạo bản sao (UNIQUE bên dưới).
ALTER TABLE notifications ADD COLUMN event_id bigint;
ALTER TABLE notifications ADD COLUMN count integer NOT NULL DEFAULT 1 CHECK (count >= 1);
CREATE UNIQUE INDEX notifications_event_uq ON notifications (event_id, user_id) WHERE event_id IS NOT NULL;
CREATE INDEX watches_target_idx ON watches (target_kind, target_id) WHERE level <> 'regular';

-- Người dùng chỉ thấy/sửa thông báo và mức theo dõi của chính mình (lớp 2). Worker dùng role BYPASSRLS và tự kiểm quyền.
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['notifications','watches'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format('CREATE POLICY own_rows ON %I FOR ALL USING (user_id = app_user_id()) WITH CHECK (user_id = app_user_id())', t);
  END LOOP;
END $$;
