-- Bảng tin trang chủ: chủ đề diễn đàn theo hoạt động gần nhất trong từng cộng đồng (câu hỏi đã có questions_list_idx).
CREATE INDEX topics_activity_idx ON topics (community_id, last_post_at DESC, id DESC) WHERE status IN ('open','closed','archived');
