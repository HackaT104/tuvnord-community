-- TÜV NORD Learning Community — SCHEMA DRAFT (thiết kế, KHÔNG phải migration sản phẩm)
-- Trạng thái: Proposed, Gate 4. Đã nạp thử trên PostgreSQL 16.15 (xem docs/DATABASE_DESIGN.md §7).
-- Môi trường production dự kiến: postgres:17 (khác bản thử 16.15; chỉ dùng tính năng có ở cả hai).
-- Giai đoạn: [P2] nền tảng/identity · [P3] Q&A, forum, moderation, notification · [P4] chat.

\set ON_ERROR_STOP on
CREATE EXTENSION IF NOT EXISTS unaccent;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE FUNCTION immutable_unaccent(text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
  AS $$ SELECT public.unaccent('public.unaccent'::regdictionary, $1) $$;

-- ===== [P2] Identity & session ================================================
CREATE TABLE users (
  id            uuid PRIMARY KEY,                       -- UUIDv7 sinh ở ứng dụng
  lms_user_id   uuid NOT NULL UNIQUE,                   -- nguồn sự thật = LMS
  display_name  text NOT NULL CHECK (char_length(display_name) BETWEEN 1 AND 120),
  role_cache    text NOT NULL CHECK (role_cache IN ('super_admin','lms_admin','instructor','learner','org_manager')),
  org_id        uuid,                                   -- tham chiếu mềm tới LMS organization
  status        text NOT NULL DEFAULT 'active' CHECK (status IN ('active','lms_disabled','deleted')),
  last_sync_at  timestamptz NOT NULL DEFAULT now(),
  created_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE sessions (
  id_hash       bytea PRIMARY KEY,                      -- SHA-256 của id phiên; không lưu id thô
  user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at    timestamptz NOT NULL DEFAULT now(),
  last_seen_at  timestamptz NOT NULL DEFAULT now(),
  expires_at    timestamptz NOT NULL,
  revoked_at    timestamptz,
  ip            inet,
  user_agent    text
);
CREATE INDEX sessions_user_idx ON sessions(user_id);
CREATE INDEX sessions_expiry_idx ON sessions(expires_at);

-- ===== [P2] Communities & membership ==========================================
CREATE TABLE communities (
  id            uuid PRIMARY KEY,
  kind          text NOT NULL CHECK (kind IN ('global','course','organization')),
  lms_ref       text,                                   -- course_id / organization_id bên LMS
  slug          text NOT NULL UNIQUE,
  name          text NOT NULL,
  description   text NOT NULL DEFAULT '',
  pre_moderation boolean NOT NULL DEFAULT false,
  newcomer_premod_posts int NOT NULL DEFAULT 3 CHECK (newcomer_premod_posts >= 0),
  status        text NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
  created_at    timestamptz NOT NULL DEFAULT now(),
  CHECK ((kind = 'global') = (lms_ref IS NULL)),
  UNIQUE (kind, lms_ref)
);

CREATE TABLE memberships (
  community_id  uuid NOT NULL REFERENCES communities(id) ON DELETE CASCADE,
  user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role          text NOT NULL CHECK (role IN ('member','expert','moderator','admin')),
  source        text NOT NULL CHECK (source IN ('lms_enrollment','organization','manual')),
  access        text NOT NULL DEFAULT 'full' CHECK (access IN ('full','readonly')),
  valid_to      timestamptz,                            -- NULL = không hết hạn
  created_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (community_id, user_id)
);
CREATE INDEX memberships_user_idx ON memberships(user_id);

-- Tập community người dùng hiện tại được thấy. SECURITY DEFINER để tránh đệ quy RLS.
CREATE FUNCTION app_user_id() RETURNS uuid LANGUAGE sql STABLE
  AS $$ SELECT nullif(current_setting('app.user_id', true), '')::uuid $$;

CREATE FUNCTION visible_communities() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = public, pg_temp
  AS $$ SELECT coalesce(array_agg(community_id), '{}')
        FROM memberships
        WHERE user_id = app_user_id() AND (valid_to IS NULL OR valid_to > now()) $$;

CREATE FUNCTION writable_communities() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = public, pg_temp
  AS $$ SELECT coalesce(array_agg(community_id), '{}')
        FROM memberships
        WHERE user_id = app_user_id() AND access = 'full' AND (valid_to IS NULL OR valid_to > now()) $$;

CREATE TABLE user_sanctions (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  user_id       uuid NOT NULL REFERENCES users(id),
  community_id  uuid REFERENCES communities(id),        -- NULL = toàn hệ thống
  kind          text NOT NULL CHECK (kind IN ('silence','suspend')),
  reason        text NOT NULL,
  created_by    uuid NOT NULL REFERENCES users(id),
  created_at    timestamptz NOT NULL DEFAULT now(),
  expires_at    timestamptz,                            -- kiểm tra lúc đọc, không chờ job
  revoked_at    timestamptz
);
CREATE INDEX user_sanctions_active_idx ON user_sanctions(user_id, expires_at) WHERE revoked_at IS NULL;

CREATE TABLE tags (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id) ON DELETE CASCADE,
  slug          text NOT NULL CHECK (slug ~ '^[a-z0-9][a-z0-9-]{0,34}$'),
  name          text NOT NULL,
  lms_ref       text,
  UNIQUE (community_id, slug)
);

-- ===== [P3] Q&A ===============================================================
CREATE TABLE questions (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id),
  author_id     uuid NOT NULL REFERENCES users(id),
  title         text NOT NULL CHECK (char_length(title) BETWEEN 6 AND 150),
  body_md       text NOT NULL CHECK (char_length(body_md) <= 65535),
  body_html     text NOT NULL,                          -- đã sanitize (allowlist) ở server
  status        text NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed','pending','hidden','deleted')),
  close_reason  text CHECK (close_reason IN ('duplicate','off_topic','resolved','other')),
  duplicate_of  uuid REFERENCES questions(id),
  accepted_answer_id uuid,
  pinned        boolean NOT NULL DEFAULT false,
  expert_requested boolean NOT NULL DEFAULT false,
  score         integer NOT NULL DEFAULT 0,
  answer_count  integer NOT NULL DEFAULT 0,
  last_activity_at timestamptz NOT NULL DEFAULT now(),
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  search_tsv    tsvector GENERATED ALWAYS AS (
                  setweight(to_tsvector('simple', immutable_unaccent(title)), 'A') ||
                  setweight(to_tsvector('simple', immutable_unaccent(body_md)), 'C')) STORED,
  UNIQUE (id, community_id),
  CHECK (status <> 'closed' OR close_reason IS NOT NULL),
  CHECK (duplicate_of IS NULL OR close_reason = 'duplicate')
);
CREATE INDEX questions_list_idx   ON questions (community_id, last_activity_at DESC, id DESC) WHERE status IN ('open','closed');
CREATE INDEX questions_author_idx ON questions (author_id);
CREATE INDEX questions_search_idx ON questions USING gin (search_tsv);
CREATE INDEX questions_title_trgm ON questions USING gin (immutable_unaccent(title) gin_trgm_ops);

CREATE TABLE answers (
  id            uuid PRIMARY KEY,
  question_id   uuid NOT NULL,
  community_id  uuid NOT NULL,
  author_id     uuid NOT NULL REFERENCES users(id),
  body_md       text NOT NULL CHECK (char_length(body_md) BETWEEN 6 AND 65535),
  body_html     text NOT NULL,
  status        text NOT NULL DEFAULT 'visible' CHECK (status IN ('visible','pending','hidden','deleted')),
  score         integer NOT NULL DEFAULT 0,
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  search_tsv    tsvector GENERATED ALWAYS AS (to_tsvector('simple', immutable_unaccent(body_md))) STORED,
  FOREIGN KEY (question_id, community_id) REFERENCES questions (id, community_id) ON DELETE CASCADE,
  UNIQUE (id, question_id)
);
CREATE INDEX answers_question_idx ON answers (question_id, score DESC, created_at);   -- Answer thiếu index này
CREATE INDEX answers_search_idx   ON answers USING gin (search_tsv);

-- Câu trả lời được chấp nhận phải thuộc ĐÚNG câu hỏi đó (ràng buộc khai báo).
ALTER TABLE questions ADD CONSTRAINT questions_accepted_fk
  FOREIGN KEY (accepted_answer_id, id) REFERENCES answers (id, question_id) DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE question_tags (
  question_id uuid NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
  tag_id      uuid NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (question_id, tag_id)
);
CREATE INDEX question_tags_tag_idx ON question_tags (tag_id);

CREATE TABLE question_votes (
  user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  question_id uuid NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
  value       smallint NOT NULL CHECK (value IN (-1, 1)),
  created_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, question_id)
);
CREATE TABLE answer_votes (
  user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  answer_id  uuid NOT NULL REFERENCES answers(id) ON DELETE CASCADE,
  value      smallint NOT NULL CHECK (value IN (-1, 1)),
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, answer_id)
);

-- ===== [P3] Forum =============================================================
CREATE TABLE categories (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id) ON DELETE CASCADE,
  parent_id     uuid REFERENCES categories(id),         -- tối đa 2 cấp (kiểm ở ứng dụng)
  slug          text NOT NULL,
  name          text NOT NULL,
  position      integer NOT NULL DEFAULT 0,
  posting       text NOT NULL DEFAULT 'everyone' CHECK (posting IN ('everyone','experts','staff')),
  pre_moderation boolean NOT NULL DEFAULT false,
  UNIQUE (community_id, parent_id, slug),
  UNIQUE (id, community_id)
);

CREATE TABLE topics (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL,
  category_id   uuid NOT NULL,
  author_id     uuid NOT NULL REFERENCES users(id),
  title         text NOT NULL CHECK (char_length(title) BETWEEN 6 AND 200),
  status        text NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed','archived','pending','removed','deleted')),
  pinned        boolean NOT NULL DEFAULT false,
  post_count    integer NOT NULL DEFAULT 0,             -- đồng thời là bộ đếm cấp post_number (khóa hàng)
  last_post_at  timestamptz NOT NULL DEFAULT now(),
  created_at    timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (category_id, community_id) REFERENCES categories (id, community_id),
  UNIQUE (id, community_id)
);
CREATE INDEX topics_list_idx ON topics (community_id, category_id, pinned DESC, last_post_at DESC, id DESC);

CREATE TABLE posts (
  id            uuid PRIMARY KEY,
  topic_id      uuid NOT NULL,
  community_id  uuid NOT NULL,
  post_number   integer NOT NULL CHECK (post_number >= 1),
  reply_to_post_number integer,
  author_id     uuid NOT NULL REFERENCES users(id),
  body_md       text NOT NULL CHECK (char_length(body_md) BETWEEN 1 AND 65535),
  body_html     text NOT NULL,
  status        text NOT NULL DEFAULT 'visible' CHECK (status IN ('visible','pending','hidden','removed','deleted')),
  like_count    integer NOT NULL DEFAULT 0,
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  search_tsv    tsvector GENERATED ALWAYS AS (to_tsvector('simple', immutable_unaccent(body_md))) STORED,
  FOREIGN KEY (topic_id, community_id) REFERENCES topics (id, community_id) ON DELETE CASCADE,
  UNIQUE (topic_id, post_number),
  CHECK (reply_to_post_number IS NULL OR reply_to_post_number < post_number)
);
CREATE INDEX posts_search_idx ON posts USING gin (search_tsv);
CREATE TABLE post_likes (
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  post_id uuid NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, post_id)
);

-- Bình luận 1 cấp dưới câu hỏi hoặc câu trả lời (đúng 1 cha, ràng buộc khai báo)
CREATE TABLE comments (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id),
  question_id   uuid REFERENCES questions(id) ON DELETE CASCADE,
  answer_id     uuid REFERENCES answers(id) ON DELETE CASCADE,
  author_id     uuid NOT NULL REFERENCES users(id),
  body          text NOT NULL CHECK (char_length(body) BETWEEN 2 AND 600),
  status        text NOT NULL DEFAULT 'visible' CHECK (status IN ('visible','pending','hidden','deleted')),
  created_at    timestamptz NOT NULL DEFAULT now(),
  CHECK (num_nonnulls(question_id, answer_id) = 1)
);
CREATE INDEX comments_question_idx ON comments (question_id) WHERE question_id IS NOT NULL;
CREATE INDEX comments_answer_idx   ON comments (answer_id)   WHERE answer_id   IS NOT NULL;

CREATE TABLE bookmarks (
  user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  question_id uuid REFERENCES questions(id) ON DELETE CASCADE,
  topic_id    uuid REFERENCES topics(id) ON DELETE CASCADE,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CHECK (num_nonnulls(question_id, topic_id) = 1)
);
CREATE UNIQUE INDEX bookmarks_q_uq ON bookmarks (user_id, question_id) WHERE question_id IS NOT NULL;
CREATE UNIQUE INDEX bookmarks_t_uq ON bookmarks (user_id, topic_id)    WHERE topic_id    IS NOT NULL;

CREATE TABLE content_revisions (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  question_id uuid REFERENCES questions(id) ON DELETE CASCADE,
  answer_id   uuid REFERENCES answers(id)   ON DELETE CASCADE,
  post_id     uuid REFERENCES posts(id)     ON DELETE CASCADE,
  editor_id   uuid NOT NULL REFERENCES users(id),
  title       text,
  body_md     text NOT NULL,
  state       text NOT NULL DEFAULT 'applied' CHECK (state IN ('applied','pending','rejected')),
  created_at  timestamptz NOT NULL DEFAULT now(),
  CHECK (num_nonnulls(question_id, answer_id, post_id) = 1)
);

-- Theo dõi / tắt thông báo. Đa hình có chủ ý: ưu tiên đơn giản; dòng mồ côi dọn bằng job.
CREATE TABLE watches (
  user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  target_kind text NOT NULL CHECK (target_kind IN ('community','question','topic','tag')),
  target_id   uuid NOT NULL,
  level       text NOT NULL CHECK (level IN ('muted','regular','watching')),
  PRIMARY KEY (user_id, target_kind, target_id)
);

-- ===== [P3] Moderation ========================================================
CREATE TABLE review_items (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id),
  kind          text NOT NULL CHECK (kind IN ('flag','pre_moderation','edit')),
  target_kind   text NOT NULL CHECK (target_kind IN ('question','answer','comment','topic','post','chat_message')),
  target_id     uuid NOT NULL,
  status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected','dismissed')),
  flag_count    integer NOT NULL DEFAULT 0,
  claimed_by    uuid REFERENCES users(id),
  resolved_by   uuid REFERENCES users(id),
  resolved_at   timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX review_items_queue_idx ON review_items (community_id, created_at) WHERE status = 'pending';
CREATE UNIQUE INDEX review_items_open_uq ON review_items (kind, target_kind, target_id) WHERE status = 'pending';

CREATE TABLE flags (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  review_item_id bigint NOT NULL REFERENCES review_items(id) ON DELETE CASCADE,
  reporter_id   uuid NOT NULL REFERENCES users(id),
  reason        text NOT NULL,
  snapshot_text text NOT NULL,                          -- nội dung lúc bị báo cáo (bằng chứng không bị sửa)
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (review_item_id, reporter_id)
);

CREATE TABLE modlog (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  community_id  uuid REFERENCES communities(id),
  actor_id      uuid NOT NULL REFERENCES users(id),
  kind          text NOT NULL CHECK (kind IN ('remove','restore','lock','unlock','pin','unpin','hide','approve','reject',
                                              'silence','suspend','unsanction','close','reopen','move','role_change')),
  target_kind   text NOT NULL,
  target_id     text NOT NULL,
  reason        text NOT NULL,
  is_revert     boolean NOT NULL DEFAULT false,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX modlog_idx ON modlog (community_id, created_at DESC);

-- ===== [P3] Notifications, outbox, chống lạm dụng =============================
CREATE TABLE notifications (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  community_id  uuid NOT NULL REFERENCES communities(id), -- để kiểm quyền lại lúc đọc
  type          text NOT NULL,
  actor_id      uuid REFERENCES users(id),
  object_kind   text NOT NULL,
  object_id     uuid NOT NULL,
  collapse_key  text,
  read_at       timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX notifications_user_idx ON notifications (user_id, id DESC);
CREATE UNIQUE INDEX notifications_collapse_uq ON notifications (user_id, collapse_key) WHERE collapse_key IS NOT NULL AND read_at IS NULL;

CREATE TABLE outbox (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  event_type    text NOT NULL,
  payload       jsonb NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  processed_at  timestamptz,
  attempts      integer NOT NULL DEFAULT 0,
  next_attempt_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX outbox_pending_idx ON outbox (next_attempt_at, id) WHERE processed_at IS NULL;

CREATE TABLE rate_limits (
  bucket        text NOT NULL,                          -- vd: 'post:user:<id>' hoặc 'login:ip:<addr>'
  window_start  timestamptz NOT NULL,
  hits          integer NOT NULL DEFAULT 0,
  PRIMARY KEY (bucket, window_start)
);

CREATE TABLE idempotency_keys (
  user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  key           text NOT NULL CHECK (char_length(key) BETWEEN 8 AND 128),
  request_hash  bytea NOT NULL,
  status_code   integer,
  response_body jsonb,
  created_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, key)
);

-- ===== [P4] Chat ==============================================================
CREATE TABLE channels (
  id            uuid PRIMARY KEY,
  community_id  uuid NOT NULL REFERENCES communities(id) ON DELETE CASCADE,
  slug          text NOT NULL,
  name          text NOT NULL,
  is_private    boolean NOT NULL DEFAULT false,
  archived      boolean NOT NULL DEFAULT false,
  UNIQUE (community_id, slug),
  UNIQUE (id, community_id)
);
CREATE TABLE channel_members (
  channel_id uuid NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
  user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  PRIMARY KEY (channel_id, user_id)
);
CREATE TABLE chat_topics (                              -- topic có id riêng: đổi tên không cần bulk UPDATE
  id            uuid PRIMARY KEY,
  channel_id    uuid NOT NULL,
  community_id  uuid NOT NULL,
  title         text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  resolved      boolean NOT NULL DEFAULT false,
  last_message_id bigint NOT NULL DEFAULT 0,
  created_at    timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (channel_id, community_id) REFERENCES channels (id, community_id) ON DELETE CASCADE,
  UNIQUE (id, community_id)
);
CREATE TABLE chat_messages (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,   -- đơn điệu: dùng làm cursor
  topic_id      uuid NOT NULL,
  community_id  uuid NOT NULL,
  author_id     uuid NOT NULL REFERENCES users(id),
  body_md       text NOT NULL CHECK (char_length(body_md) BETWEEN 1 AND 8000),
  body_html     text NOT NULL,
  status        text NOT NULL DEFAULT 'visible' CHECK (status IN ('visible','removed','deleted')),
  edited_at     timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (topic_id, community_id) REFERENCES chat_topics (id, community_id) ON DELETE CASCADE
);
CREATE INDEX chat_messages_topic_idx ON chat_messages (topic_id, id);
CREATE TABLE chat_reactions (
  message_id bigint NOT NULL REFERENCES chat_messages(id) ON DELETE CASCADE,
  user_id    uuid   NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  emoji      text   NOT NULL CHECK (char_length(emoji) <= 32),
  PRIMARY KEY (message_id, user_id, emoji)
);
-- Unread = số tin có id > last_read_message_id (đếm có giới hạn), KHÔNG một hàng cho mỗi (user, message).
CREATE TABLE chat_read_cursors (
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  topic_id uuid NOT NULL REFERENCES chat_topics(id) ON DELETE CASCADE,
  last_read_message_id bigint NOT NULL DEFAULT 0,
  muted boolean NOT NULL DEFAULT false,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, topic_id)
);

-- ===== Row-Level Security: lớp phòng thủ thứ hai cho cô lập community ==========
-- Ứng dụng kết nối bằng role KHÔNG sở hữu bảng và KHÔNG có BYPASSRLS; mỗi giao dịch SET LOCAL app.user_id.
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['questions','answers','comments','topics','posts','chat_topics','chat_messages']
  LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY community_read ON %I FOR SELECT
                      USING (community_id = ANY ((SELECT visible_communities())::uuid[]))$p$, t);
    EXECUTE format($p$CREATE POLICY community_write ON %I FOR ALL
                      USING (community_id = ANY ((SELECT writable_communities())::uuid[]))
                      WITH CHECK (community_id = ANY ((SELECT writable_communities())::uuid[]))$p$, t);
  END LOOP;
END $$;
