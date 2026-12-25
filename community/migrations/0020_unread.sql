-- Chưa đọc theo từng cộng đồng của người dùng hiện tại (app.user_id), chỉ các cộng đồng còn quyền.
-- Điều kiện phải giống `services::notify` (N_WHERE) và `services::chat` (unread_sql): test so tổng ở đây với hai số đếm đó.
-- SECURITY INVOKER: RLS vẫn áp dụng. Tin nhắn đếm tối đa 100 mỗi cộng đồng.
CREATE FUNCTION unread_by_community() RETURNS TABLE (community_id uuid, notifications bigint, messages bigint)
  LANGUAGE sql STABLE SET search_path = public, pg_temp
  AS $$
  WITH ok AS MATERIALIZED (
    SELECT m.community_id AS id FROM memberships m JOIN users u ON u.id = m.user_id AND u.status = 'active'
    WHERE m.user_id = app_user_id() AND (m.valid_to IS NULL OR m.valid_to > now())
      AND NOT EXISTS (SELECT 1 FROM user_sanctions s WHERE s.user_id = m.user_id AND s.kind = 'suspend' AND s.revoked_at IS NULL
                      AND (s.expires_at IS NULL OR s.expires_at > now()) AND (s.community_id IS NULL OR s.community_id = m.community_id))
  ), n AS (
    SELECT n.community_id AS id, count(*) AS c FROM notifications n
    LEFT JOIN questions q ON n.object_kind = 'question' AND q.id = n.object_id
    LEFT JOIN topics t ON n.object_kind = 'topic' AND t.id = n.object_id
    LEFT JOIN chat_topics ct ON n.object_kind = 'chat_topic' AND ct.id = n.object_id
    WHERE n.user_id = app_user_id() AND n.read_at IS NULL
      AND (starts_with(n.type, 'moderated_') OR starts_with(n.type, 'file_')
        OR (n.object_kind = 'question' AND q.status IN ('open','closed'))
        OR (n.object_kind = 'topic' AND t.status IN ('open','closed','archived'))
        OR (n.object_kind = 'chat_topic' AND ct.last_message_id > 0))
    GROUP BY 1
  ), b AS MATERIALIZED (
    SELECT t.id, t.community_id, COALESCE(c.last_read_message_id, 0) AS cur, mb.created_at AS joined
    FROM chat_topics t
    JOIN channels ch ON ch.id = t.channel_id AND NOT ch.archived
    LEFT JOIN chat_channel_prefs p ON p.channel_id = ch.id AND p.user_id = app_user_id()
    LEFT JOIN chat_read_cursors c ON c.topic_id = t.id AND c.user_id = app_user_id()
    LEFT JOIN memberships mb ON mb.community_id = t.community_id AND mb.user_id = app_user_id()
    WHERE t.last_message_id > COALESCE(c.last_read_message_id, 0)
      AND (COALESCE(c.last_read_message_id, 0) > 0 OR t.last_message_at >= mb.created_at)
      AND t.community_id IN (SELECT id FROM ok) AND NOT COALESCE(p.muted, false) AND NOT COALESCE(c.muted, false)
  )
  SELECT ok.id, COALESCE(n.c, 0), x.c FROM ok
  LEFT JOIN n ON n.id = ok.id
  CROSS JOIN LATERAL (SELECT count(*) AS c FROM (
    SELECT 1 FROM b CROSS JOIN LATERAL (SELECT 1 FROM chat_messages m
        WHERE m.topic_id = b.id AND m.id > b.cur AND m.status = 'visible' AND m.author_id <> app_user_id()
          AND (b.cur > 0 OR m.created_at >= b.joined) LIMIT 100) s
    WHERE b.community_id = ok.id LIMIT 100) z) x
$$;

-- Con số cho LMS (`/sso/unread`, ADR-031): role `community_avatar` chỉ gọi được hàm này, không đọc được bảng nào.
-- Người chưa từng vào Community hoặc đang bị khóa: 0. Chỉ đặt biến phiên trong giao dịch, không ghi gì.
CREATE FUNCTION lms_unread(p_user uuid) RETURNS bigint
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp
  AS $$
DECLARE me uuid;
BEGIN
  SELECT id INTO me FROM users WHERE lms_user_id = p_user AND status = 'active';
  IF me IS NULL THEN RETURN 0; END IF;
  PERFORM set_config('app.user_id', me::text, true);
  RETURN (SELECT COALESCE(sum(notifications + messages), 0)::bigint FROM unread_by_community());
END $$;
REVOKE ALL ON FUNCTION lms_unread(uuid) FROM PUBLIC;
