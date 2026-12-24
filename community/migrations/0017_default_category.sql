-- Chuyên mục mặc định: không có chuyên mục thì không ai mở được thảo luận, mà cộng đồng được tạo tự động theo khóa học.
-- Là trigger như kênh "Chung" của chat (0006): cộng đồng tạo bằng cách nào, bản mã nào cũng có.
CREATE FUNCTION create_default_category() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
  SET search_path = public, pg_temp AS $$
BEGIN
  INSERT INTO categories(id, community_id, slug, name) VALUES (gen_random_uuid(), NEW.id, 'thao-luan-chung', 'Thảo luận chung');
  RETURN NEW;
END $$;
CREATE TRIGGER communities_default_category AFTER INSERT ON communities FOR EACH ROW EXECUTE FUNCTION create_default_category();
-- Cộng đồng đang có: chỉ thêm khi chưa có chuyên mục nào mà mọi thành viên đều đăng được.
INSERT INTO categories(id, community_id, slug, name)
  SELECT gen_random_uuid(), c.id, 'thao-luan-chung', 'Thảo luận chung' FROM communities c
  WHERE NOT EXISTS (SELECT 1 FROM categories k WHERE k.community_id = c.id AND (k.posting = 'everyone' OR k.slug = 'thao-luan-chung'));
