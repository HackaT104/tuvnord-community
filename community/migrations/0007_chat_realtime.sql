-- Phase 4 T2: realtime. Hub trong tiến trình nghe NOTIFY thay vì đọc outbox theo id: id cấp trước commit nên đọc theo
-- `id > N` có thể sót; NOTIFY chỉ phát khi commit và theo đúng thứ tự commit (ADR-020).
CREATE FUNCTION outbox_notify_chat() RETURNS trigger LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
BEGIN
  -- Chỉ gửi định danh, KHÔNG gửi nội dung tin: mọi role trong database đều LISTEN được.
  PERFORM pg_notify('chat_events', jsonb_build_object('outbox_id', NEW.id, 'event', NEW.event_type, 'p', NEW.payload)::text);
  RETURN NULL;
END $$;
CREATE TRIGGER outbox_chat_notify AFTER INSERT ON outbox FOR EACH ROW
  WHEN (NEW.event_type LIKE 'chat.%') EXECUTE FUNCTION outbox_notify_chat();

-- Trong các phiên cho trước, phiên nào NGAY LÚC NÀY đọc được channel: phiên còn hiệu lực, tài khoản active, membership còn hạn,
-- không bị suspend, và (kênh công khai | staff | thành viên kênh). Phải khớp visible_channels() + policy của service (có test đối chiếu).
-- DEFINER vì memberships/user_sanctions/channel_members có RLS theo app.user_id; đầu vào là SHA-256 của token phiên nên không
-- dùng để dò tư cách thành viên của người khác được.
CREATE FUNCTION chat_audience(p_channel uuid, p_sessions bytea[], p_idle_mins integer)
RETURNS TABLE (id_hash bytea, user_id uuid, global_role text, member_role text, access text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT s.id_hash, u.id, u.role_cache, m.role, m.access
  FROM sessions s
  JOIN users u ON u.id = s.user_id AND u.status = 'active'
  JOIN channels c ON c.id = p_channel
  JOIN memberships m ON m.user_id = u.id AND m.community_id = c.community_id AND (m.valid_to IS NULL OR m.valid_to > now())
  WHERE s.id_hash = ANY (p_sessions) AND s.revoked_at IS NULL AND s.expires_at > now()
    AND s.last_seen_at > now() - make_interval(mins => p_idle_mins)
    AND NOT EXISTS (SELECT 1 FROM user_sanctions x WHERE x.user_id = u.id AND x.kind = 'suspend' AND x.revoked_at IS NULL
                    AND (x.expires_at IS NULL OR x.expires_at > now()) AND (x.community_id IS NULL OR x.community_id = c.community_id))
    AND (NOT c.is_private OR m.role IN ('moderator', 'admin')
         OR EXISTS (SELECT 1 FROM channel_members cm WHERE cm.channel_id = c.id AND cm.user_id = u.id)) $$;
REVOKE ALL ON FUNCTION chat_audience(uuid, bytea[], integer) FROM PUBLIC;
