-- D11: quét virus PDF. Chỉ tệp `clean` tải về được; giá trị mặc định là chưa quét, nên quên ghi thì tệp bị khóa chứ không mở.
ALTER TABLE attachments
  ADD COLUMN scan text NOT NULL DEFAULT 'pending' CHECK (scan IN ('pending','clean','infected','encrypted','unscannable')),
  -- Tên mẫu ClamAV báo (chỉ để điều tra, không hiện cho người dùng).
  ADD COLUMN scan_detail text,
  -- Lần thử gần nhất, kể cả khi hỏng.
  ADD COLUMN scanned_at timestamptz,
  ADD COLUMN scan_attempts integer NOT NULL DEFAULT 0,
  -- Tệp bị chặn đã xóa khỏi đĩa; hàng được giữ (mã băm, tên mẫu) để điều tra.
  ADD COLUMN file_gone boolean NOT NULL DEFAULT false;
-- Ảnh đã được mã hóa lại lúc tải lên. PDF tải lên trước đây vào hàng chờ.
-- Bảng bật FORCE RLS nên chủ bảng cũng không thấy hàng nào: phải tạm bỏ (cùng transaction, không ai thấy trạng thái giữa chừng).
ALTER TABLE attachments NO FORCE ROW LEVEL SECURITY;
UPDATE attachments SET scan = 'clean' WHERE kind = 'image';
ALTER TABLE attachments FORCE ROW LEVEL SECURITY;
CREATE INDEX attachments_scan_idx ON attachments (scan_attempts, created_at) WHERE scan = 'pending';
CREATE INDEX attachments_blocked_idx ON attachments (id) WHERE scan NOT IN ('pending','clean') AND NOT file_gone;
-- API không được tự nhận một PDF là sạch, kể cả khi mã có lỗi (quyền UPDATE cột `scan` cũng không cấp cho nó, xem grants.sql).
ALTER POLICY own_insert ON attachments WITH CHECK (
  uploader_id = app_user_id() AND target_id IS NULL AND community_id = ANY ((SELECT writable_communities())::uuid[])
  AND (scan = 'pending' OR kind = 'image'));
