-- Phase 4 T8. Ý nghĩa quyền KHÔNG đổi; chỉ đổi cách tính.

-- Các hàm này chạy ở MỌI truy vấn qua RLS. Hàm `LANGUAGE sql` SECURITY DEFINER bị phân tích và lập kế hoạch lại ở mỗi truy vấn;
-- plpgsql giữ kế hoạch theo phiên (đo: 0,04 → 0,01 ms mỗi lần gọi). Điều kiện giữ nguyên từng chữ.
CREATE OR REPLACE FUNCTION visible_communities() RETURNS uuid[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  RETURN (
    SELECT coalesce(array_agg(community_id), '{}') FROM memberships
    WHERE user_id = app_user_id() AND (valid_to IS NULL OR valid_to > now())
  );
END $$;
CREATE OR REPLACE FUNCTION writable_communities() RETURNS uuid[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  RETURN (
    SELECT coalesce(array_agg(community_id), '{}') FROM memberships
    WHERE user_id = app_user_id() AND access = 'full' AND (valid_to IS NULL OR valid_to > now())
  );
END $$;
CREATE OR REPLACE FUNCTION staff_communities(need_write boolean) RETURNS uuid[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  RETURN (
    SELECT coalesce(array_agg(community_id), '{}') FROM memberships
    WHERE user_id = app_user_id()
      AND role IN ('moderator', 'admin') AND (NOT need_write OR access = 'full') AND (valid_to IS NULL OR valid_to > now())
  );
END $$;
CREATE OR REPLACE FUNCTION admin_communities() RETURNS uuid[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  RETURN (
    SELECT coalesce(array_agg(community_id), '{}') FROM memberships
    WHERE user_id = app_user_id() AND role = 'admin' AND access = 'full' AND (valid_to IS NULL OR valid_to > now())
  );
END $$;

-- Subquery vô hướng: danh sách community chỉ tính một lần thay vì cho mỗi hàng của channels.
CREATE OR REPLACE FUNCTION visible_channels() RETURNS uuid[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  RETURN (
    SELECT coalesce(array_agg(c.id), '{}') FROM channels c
    WHERE c.community_id = ANY ((SELECT visible_communities())::uuid[])
      AND (NOT c.is_private
           OR c.community_id = ANY ((SELECT staff_communities(false))::uuid[])
           OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = c.id AND m.user_id = app_user_id()))
  );
END $$;

-- Bộ đếm giới hạn tần suất: mất khi database sập là chấp nhận được (cửa sổ dài nhất 1 giờ), đổi lại mỗi lần đếm không phải
-- chờ ghi WAL xuống đĩa.
ALTER TABLE rate_limits SET UNLOGGED;

-- Phục vụ tác vụ dọn (store::retention).
CREATE INDEX rate_limits_window_idx ON rate_limits (window_start);
CREATE INDEX idempotency_created_idx ON idempotency_keys (created_at);
CREATE INDEX sessions_expires_idx ON sessions (expires_at);
CREATE INDEX outbox_processed_idx ON outbox (processed_at) WHERE processed_at IS NOT NULL;
