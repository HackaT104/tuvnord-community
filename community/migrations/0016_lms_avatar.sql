-- Ảnh đại diện dùng chung với LMS (ADR-028). Người đã có tài khoản Community: `users.avatar` là nơi lưu duy nhất, như cũ.
-- Người chưa từng vào Community mà đã chọn ảnh ở LMS: giữ tạm ở đây, chuyển sang `users` lúc tài khoản được tạo.
CREATE TABLE lms_avatars (
  lms_user_id  uuid PRIMARY KEY,
  avatar       smallint NOT NULL CHECK (avatar BETWEEN 1 AND 24)
);

-- Khóa theo người: đổi ảnh đúng lúc tài khoản đang được tạo thì hai bên phải nối tiếp nhau, nếu không ảnh vừa chọn sẽ kẹt ở bảng tạm.
CREATE FUNCTION lms_avatar_lock(p_user uuid) RETURNS void
  LANGUAGE sql SET search_path = pg_catalog
  AS $$ SELECT pg_advisory_xact_lock(hashtextextended('lms_avatar:' || p_user, 0)) $$;

-- Là trigger chứ không nằm trong mã ứng dụng để bản cũ (sau khi quay lui) cũng nhận đúng ảnh.
-- AFTER INSERT: lần đăng nhập sau (ON CONFLICT DO UPDATE) không chạy vào đây.
CREATE FUNCTION users_take_lms_avatar() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog
  AS $$
DECLARE a smallint;
BEGIN
  PERFORM public.lms_avatar_lock(NEW.lms_user_id);
  DELETE FROM public.lms_avatars WHERE lms_user_id = NEW.lms_user_id RETURNING avatar INTO a;
  IF a IS NOT NULL THEN
    UPDATE public.users SET avatar = a WHERE id = NEW.id;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER users_take_lms_avatar AFTER INSERT ON users FOR EACH ROW EXECUTE FUNCTION users_take_lms_avatar();

-- Hai hàm dưới là tất cả những gì role `community_avatar` làm được (grants.sql): không đọc hay ghi thẳng bảng nào.
-- Không có dòng nào = chưa chọn ảnh và chưa có tài khoản.
CREATE FUNCTION lms_avatar_get(p_user uuid) RETURNS TABLE (avatar smallint, locked boolean)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog
  AS $$
  SELECT u.avatar, u.status <> 'active' FROM public.users u WHERE u.lms_user_id = p_user
  UNION ALL
  SELECT l.avatar, false FROM public.lms_avatars l WHERE l.lms_user_id = p_user
$$;

-- false = tài khoản Community đang bị khóa, không đổi gì. p_avatar NULL = bỏ ảnh.
CREATE FUNCTION lms_avatar_set(p_user uuid, p_avatar smallint) RETURNS boolean
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog
  AS $$
DECLARE st text;
BEGIN
  PERFORM public.lms_avatar_lock(p_user);
  SELECT status INTO st FROM public.users WHERE lms_user_id = p_user;
  IF st IS NOT NULL THEN
    UPDATE public.users SET avatar = p_avatar WHERE lms_user_id = p_user AND status = 'active';
    RETURN FOUND;
  END IF;
  IF p_avatar IS NULL THEN
    DELETE FROM public.lms_avatars WHERE lms_user_id = p_user;
  ELSE
    INSERT INTO public.lms_avatars(lms_user_id, avatar) VALUES (p_user, p_avatar)
      ON CONFLICT (lms_user_id) DO UPDATE SET avatar = EXCLUDED.avatar;
  END IF;
  RETURN true;
END $$;

REVOKE ALL ON FUNCTION lms_avatar_lock(uuid), users_take_lms_avatar(), lms_avatar_get(uuid), lms_avatar_set(uuid, smallint) FROM PUBLIC;
