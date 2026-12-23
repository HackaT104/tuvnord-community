-- S9: RLS cho 4 bảng moderation (lớp phòng thủ thứ hai; lớp đầu vẫn là policy ở service).
-- Cố ý KHÔNG `FORCE ROW LEVEL SECURITY`: chủ bảng (role migrate) và các hàm SECURITY DEFINER bên dưới
-- bỏ qua RLS; role ứng dụng `community_app` (không sở hữu bảng, không BYPASSRLS) bị ràng buộc.

-- Community mà người dùng hiện tại là staff (moderator/admin). need_write ⇒ còn phải có quyền ghi đầy đủ.
CREATE FUNCTION staff_communities(need_write boolean) RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = public, pg_temp
  AS $$ SELECT coalesce(array_agg(community_id), '{}')
        FROM memberships
        WHERE user_id = app_user_id() AND role IN ('moderator','admin')
          AND (NOT need_write OR access = 'full') AND (valid_to IS NULL OR valid_to > now()) $$;

ALTER TABLE review_items ENABLE ROW LEVEL SECURITY;
CREATE POLICY staff_read   ON review_items FOR SELECT USING (community_id = ANY ((SELECT staff_communities(false))::uuid[]));
CREATE POLICY member_submit ON review_items FOR INSERT WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]));
CREATE POLICY staff_update ON review_items FOR UPDATE
  USING (community_id = ANY ((SELECT staff_communities(true))::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT staff_communities(true))::uuid[]));

-- flags: người báo cáo KHÔNG đọc/ghi trực tiếp (chỉ qua flag_submit). Staff đọc qua review_items mà họ thấy được.
ALTER TABLE flags ENABLE ROW LEVEL SECURITY;
CREATE POLICY staff_read ON flags FOR SELECT USING (review_item_id IN (SELECT id FROM review_items));

ALTER TABLE modlog ENABLE ROW LEVEL SECURITY;
CREATE POLICY staff_read ON modlog FOR SELECT USING (community_id = ANY ((SELECT staff_communities(false))::uuid[]));
-- Ghi: thành viên ghi được; actor là chính mình, hoặc NULL (hệ thống, vd. tự ẩn khi đủ báo cáo).
CREATE POLICY write_own ON modlog FOR INSERT
  WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]) AND (actor_id IS NULL OR actor_id = app_user_id()));

ALTER TABLE user_sanctions ENABLE ROW LEVEL SECURITY;
CREATE POLICY read_own_or_staff ON user_sanctions FOR SELECT
  USING (user_id = app_user_id() OR community_id = ANY ((SELECT staff_communities(false))::uuid[]));
CREATE POLICY staff_insert ON user_sanctions FOR INSERT WITH CHECK (community_id = ANY ((SELECT staff_communities(true))::uuid[]));
CREATE POLICY staff_update ON user_sanctions FOR UPDATE
  USING (community_id = ANY ((SELECT staff_communities(true))::uuid[]))
  WITH CHECK (community_id = ANY ((SELECT staff_communities(true))::uuid[]));

-- Đường hẹp duy nhất để thành viên thường tạo báo cáo: kiểm quyền ghi, upsert review item (khóa hàng),
-- thêm báo cáo của CHÍNH người gọi, đếm lại. Trả về số báo cáo hiện tại.
CREATE FUNCTION flag_submit(p_community uuid, p_target_kind text, p_target_id uuid, p_reason text, p_snapshot text)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE me uuid := app_user_id(); item bigint; n integer;
BEGIN
  IF me IS NULL OR NOT (p_community = ANY (writable_communities())) THEN
    RAISE EXCEPTION 'flag_submit: không có quyền ghi trong community' USING ERRCODE = '42501';
  END IF;
  INSERT INTO review_items(community_id, kind, target_kind, target_id) VALUES (p_community, 'flag', p_target_kind, p_target_id)
    ON CONFLICT (kind, target_kind, target_id) WHERE status = 'pending' DO UPDATE SET kind = EXCLUDED.kind
    RETURNING id INTO item;
  INSERT INTO flags(review_item_id, reporter_id, reason, snapshot_text) VALUES (item, me, p_reason, p_snapshot)
    ON CONFLICT (review_item_id, reporter_id) DO NOTHING;
  UPDATE review_items SET flag_count = (SELECT count(*) FROM flags WHERE review_item_id = item) WHERE id = item
    RETURNING flag_count INTO n;
  RETURN n;
END $$;
