-- Quản trị viên LMS (super_admin, lms_admin) là quản trị viên của MỌI cộng đồng, kể cả khóa họ không ghi danh (ADR-029).
-- Cấp bằng dòng membership thật: RLS, tìm kiếm, chat, realtime và thông báo đều dựa vào memberships, không có đường tắt riêng.
ALTER TABLE memberships DROP CONSTRAINT memberships_source_check;
ALTER TABLE memberships ADD CONSTRAINT memberships_source_check CHECK (source IN ('lms_enrollment','organization','manual','lms_admin'));

CREATE FUNCTION grant_lms_admins(p_user uuid, p_community uuid) RETURNS void LANGUAGE sql SECURITY DEFINER
  SET search_path = public, pg_temp AS $$
  INSERT INTO memberships(community_id, user_id, role, source, access)
    SELECT c.id, u.id, 'admin', 'lms_admin', 'full' FROM users u CROSS JOIN communities c
    WHERE u.role_cache IN ('super_admin','lms_admin')
      AND (p_user IS NULL OR u.id = p_user) AND (p_community IS NULL OR c.id = p_community)
    ORDER BY c.id, u.id
  ON CONFLICT (community_id, user_id) DO UPDATE SET role = 'admin', source = 'lms_admin', access = 'full', valid_to = NULL
    WHERE (memberships.role, memberships.access) <> ('admin','full') OR memberships.valid_to IS NOT NULL;
$$;

-- Đồng bộ LMS ghi role_cache ở mọi lượt (kể cả không đổi) nên quyền tự bù nếu lỡ thiếu; thôi làm quản trị thì mất quyền ngay
-- trong lượt đó, rồi phần còn lại của lượt đồng bộ cấp lại đúng quyền theo ghi danh.
CREATE FUNCTION users_lms_admin() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
  SET search_path = public, pg_temp AS $$
BEGIN
  IF NEW.role_cache IN ('super_admin','lms_admin') THEN
    PERFORM grant_lms_admins(NEW.id, NULL);
  ELSIF TG_OP = 'UPDATE' THEN
    DELETE FROM memberships WHERE user_id = NEW.id AND source = 'lms_admin';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER users_lms_admin AFTER INSERT OR UPDATE OF role_cache ON users FOR EACH ROW EXECUTE FUNCTION users_lms_admin();

CREATE FUNCTION communities_lms_admins() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
  SET search_path = public, pg_temp AS $$
BEGIN
  PERFORM grant_lms_admins(NULL, NEW.id);
  RETURN NEW;
END $$;
CREATE TRIGGER communities_lms_admins AFTER INSERT ON communities FOR EACH ROW EXECUTE FUNCTION communities_lms_admins();

REVOKE ALL ON FUNCTION grant_lms_admins(uuid, uuid) FROM PUBLIC;
SELECT grant_lms_admins(NULL, NULL);
