-- S5: tìm kiếm tiêu đề topic diễn đàn có index (posts chỉ có tsvector của nội dung).
ALTER TABLE topics ADD COLUMN search_tsv tsvector
  GENERATED ALWAYS AS (setweight(to_tsvector('simple', immutable_unaccent(title)), 'A')) STORED;
CREATE INDEX topics_search_idx ON topics USING gin (search_tsv);

-- Truy vấn tìm kiếm lấy tối đa N ứng viên mới nhất mỗi nhánh rồi mới xếp hạng; các index này cho phép duyệt theo thời gian và dừng sớm
-- khi từ khóa rất phổ biến (questions dùng lại questions_list_idx theo last_activity_at).
CREATE INDEX answers_recent_idx ON answers (community_id, created_at DESC, id DESC) WHERE status = 'visible';
CREATE INDEX posts_recent_idx   ON posts   (community_id, created_at DESC, id DESC) WHERE status = 'visible';
CREATE INDEX topics_recent_idx  ON topics  (community_id, created_at DESC, id DESC) WHERE status IN ('open','closed','archived');
