-- S9: dữ liệu GIẢ quy mô thực cho benchmark API. Chạy bằng superuser trên DB đã migrate (0001–0005). KHÔNG chứa dữ liệu thật.
-- Quy mô: 20.000 user · 150 community · 200k câu hỏi · 500k câu trả lời · 300k bình luận · 15k topic · 150k post · 600k thông báo.
\set ON_ERROR_STOP on
\timing on
SELECT setseed(0.42);
CREATE TEMP TABLE ws AS SELECT array[
 'kiểm','toán','đánh','giá','nội','bộ','quy','trình','chất','lượng','đào','tạo','chứng','nhận','tiêu','chuẩn',
 'an','toàn','thông','tin','rủi','ro','khách','hàng','hệ','thống','quản','lý','tài','liệu','hồ','sơ','kế','hoạch',
 'cải','tiến','liên','tục','năng','lực','nhân','sự','bảo','mật','dữ','liệu','tuân','thủ','pháp','luật','môi','trường',
 'sức','khỏe','nghề','nghiệp','viên','trưởng','đoàn','phòng','ngừa','khắc','phục','hành','động'] AS a;
CREATE FUNCTION pg_temp.ph(seed bigint, n bigint) RETURNS text LANGUAGE sql STABLE AS
 $$ SELECT string_agg((SELECT a[1 + ((seed * 2654435761 + k * 40503 + k*k*17) % 64)::int] FROM ws), ' ') FROM generate_series(1::bigint, n) k $$;

INSERT INTO communities(id,kind,lms_ref,slug,name)
 SELECT gen_random_uuid(), CASE WHEN g=1 THEN 'global' WHEN g<=101 THEN 'course' ELSE 'organization' END,
        CASE WHEN g=1 THEN NULL ELSE 'ref'||g END, 'c'||g, 'Community '||g FROM generate_series(1::bigint,150) g;
CREATE TEMP TABLE cc AS SELECT id, row_number() OVER (ORDER BY slug::text = 'c1' DESC, length(slug), slug) rn, kind FROM communities;
CREATE UNIQUE INDEX ON cc(rn);
INSERT INTO users(id,lms_user_id,display_name,role_cache)
 SELECT gen_random_uuid(), gen_random_uuid(), 'Người dùng '||g, 'learner' FROM generate_series(1::bigint,20000) g;
CREATE TEMP TABLE uu AS SELECT id, row_number() OVER (ORDER BY id) rn FROM users;
CREATE UNIQUE INDEX ON uu(rn);

-- Thành viên: mọi người ở community toàn cục; 3 course ngẫu nhiên; 1 organization.
INSERT INTO memberships(community_id,user_id,role,source,access)
 SELECT (SELECT id FROM cc WHERE rn=1), id, CASE WHEN rn <= 60 THEN 'moderator' ELSE 'member' END, 'manual', 'full' FROM uu;
INSERT INTO memberships(community_id,user_id,role,source,access)
 SELECT DISTINCT ON (u.rn, c.rn) c.id, u.id, CASE WHEN u.rn <= 60 THEN 'moderator' ELSE 'member' END, 'manual', 'full'
 FROM uu u CROSS JOIN LATERAL (SELECT id, rn FROM cc WHERE rn BETWEEN 2 AND 101 AND u.rn IS NOT NULL ORDER BY random() LIMIT 3) c;
INSERT INTO memberships(community_id,user_id,role,source,access)
 SELECT c.id, u.id, 'member', 'manual', 'full' FROM uu u JOIN cc c ON c.rn = 102 + (u.rn % 49);

-- Tag + chuyên mục mỗi community.
INSERT INTO tags(id,community_id,slug,name) SELECT gen_random_uuid(), c.id, 'tag'||t, 'Thẻ '||t FROM cc c, generate_series(1::bigint,12) t;
INSERT INTO categories(id,community_id,slug,name) SELECT gen_random_uuid(), c.id, 'cat'||t, 'Chuyên mục '||t FROM cc c, generate_series(1::bigint,4) t;

-- Câu hỏi: 30% ở community toàn cục, còn lại lệch về community nhỏ chỉ số.
INSERT INTO questions(id,community_id,author_id,title,body_md,body_html,created_at,last_activity_at,score)
 SELECT gen_random_uuid(),
        (SELECT id FROM cc WHERE rn = CASE WHEN g % 10 < 3 THEN 1 ELSE 2 + floor(power(((g*7919)%100000)/100000.0, 2) * 148)::int END),
        (SELECT id FROM uu WHERE rn = 1 + (g*104729) % 20000),
        pg_temp.ph(g, 6 + g%4), pg_temp.ph(g+1, 40), '<p>'||pg_temp.ph(g+1, 40)||'</p>',
        now() - (g || ' minutes')::interval, now() - (g || ' minutes')::interval, (g % 17)
 FROM generate_series(1::bigint,200000) g;
CREATE TEMP TABLE qq AS SELECT id, community_id, row_number() OVER (ORDER BY created_at DESC) rn FROM questions;
CREATE UNIQUE INDEX ON qq(rn);
INSERT INTO question_tags(question_id,tag_id)
 SELECT q.id, (SELECT t.id FROM tags t WHERE t.community_id=q.community_id AND t.slug = 'tag'||(1 + (q.rn % 12))) FROM qq q;
INSERT INTO question_tags(question_id,tag_id)
 SELECT q.id, (SELECT t.id FROM tags t WHERE t.community_id=q.community_id AND t.slug = 'tag'||(1 + ((q.rn+5) % 12))) FROM qq q WHERE q.rn % 3 = 0;

INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html,created_at,updated_at,score)
 SELECT gen_random_uuid(), q.id, q.community_id, (SELECT id FROM uu WHERE rn = 1 + (g*15485863) % 20000),
        pg_temp.ph(g+7, 30), '<p>'||pg_temp.ph(g+7, 30)||'</p>', now() - (g || ' seconds')::interval, now() - (g || ' seconds')::interval, g % 9
 FROM generate_series(1::bigint,500000) g JOIN qq q ON q.rn = 1 + floor(power(((g*7919)%500000)/500000.0, 1.5) * 199999)::int;
UPDATE questions q SET answer_count = s.n FROM (SELECT question_id, count(*) n FROM answers GROUP BY 1) s WHERE s.question_id = q.id;
UPDATE questions q SET accepted_answer_id = (SELECT a.id FROM answers a WHERE a.question_id = q.id ORDER BY a.score DESC, a.id LIMIT 1)
 WHERE answer_count > 0 AND (hashtext(q.id::text) % 3) = 0;
INSERT INTO comments(id,community_id,question_id,author_id,body)
 SELECT gen_random_uuid(), q.community_id, q.id, (SELECT id FROM uu WHERE rn = 1 + (g*32452843) % 20000), pg_temp.ph(g+3, 12)
 FROM generate_series(1::bigint,300000) g JOIN qq q ON q.rn = 1 + (g*7919) % 200000;

-- Diễn đàn.
INSERT INTO topics(id,community_id,category_id,author_id,title,created_at,last_post_at)
 SELECT gen_random_uuid(), c.id, (SELECT id FROM categories k WHERE k.community_id = c.id AND k.slug='cat'||(1 + g%4)),
        (SELECT id FROM uu WHERE rn = 1 + (g*104729) % 20000), pg_temp.ph(g+11, 6), now() - (g || ' minutes')::interval, now() - (g || ' minutes')::interval
 FROM generate_series(1::bigint,15000) g JOIN cc c ON c.rn = 1 + (g % 101);
CREATE TEMP TABLE tt AS SELECT id, community_id, row_number() OVER (ORDER BY created_at DESC) rn FROM topics;
CREATE UNIQUE INDEX ON tt(rn);
INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html,created_at,updated_at)
 SELECT gen_random_uuid(), t.id, t.community_id, row_number() OVER (PARTITION BY t.id ORDER BY g), (SELECT id FROM uu WHERE rn = 1 + (g*15485863) % 20000),
        pg_temp.ph(g+13, 30), '<p>'||pg_temp.ph(g+13, 30)||'</p>', now() - (g || ' seconds')::interval, now() - (g || ' seconds')::interval
 FROM generate_series(1::bigint,150000) g JOIN tt t ON t.rn = 1 + (g % 15000);
UPDATE topics t SET post_count = s.n FROM (SELECT topic_id, count(*) n FROM posts GROUP BY 1) s WHERE s.topic_id = t.id;

-- Thông báo (35% chưa đọc) và theo dõi.
INSERT INTO notifications(user_id,community_id,type,actor_id,object_kind,object_id,read_at,created_at,count)
 SELECT (SELECT id FROM uu WHERE rn = 1 + (g % 20000)), q.community_id, 'answer', (SELECT id FROM uu WHERE rn = 1 + (g*7919) % 20000), 'question', q.id,
        CASE WHEN g % 100 < 35 THEN NULL ELSE now() END, now() - (g || ' seconds')::interval, 1
 FROM generate_series(1::bigint,600000) g JOIN qq q ON q.rn = 1 + (g*104729) % 200000;
INSERT INTO watches(user_id,target_kind,target_id,level)
 SELECT DISTINCT ON (u.id, q.id) u.id, 'question', q.id, 'regular' FROM generate_series(1::bigint,60000) g
 JOIN uu u ON u.rn = 1 + (g % 20000) JOIN qq q ON q.rn = 1 + (g*104729) % 200000;

-- Hàng đợi duyệt + modlog + án phạt còn hạn (để đo trang kiểm duyệt có dữ liệu).
INSERT INTO review_items(community_id,kind,target_kind,target_id,flag_count)
 SELECT q.community_id, 'flag', 'question', q.id, 1 + g%2 FROM generate_series(1::bigint,3000) g JOIN qq q ON q.rn = 1 + (g*7919) % 200000;
INSERT INTO flags(review_item_id,reporter_id,reason,snapshot_text)
 SELECT r.id, (SELECT id FROM uu WHERE rn = 1 + (r.id*13) % 20000), 'Quảng cáo', 'snap' FROM review_items r;
INSERT INTO modlog(community_id,actor_id,kind,target_kind,target_id,reason)
 SELECT q.community_id, (SELECT id FROM uu WHERE rn = 1 + g % 60), 'hide', 'question', q.id::text, 'Seed' FROM generate_series(1::bigint,50000) g JOIN qq q ON q.rn = 1 + (g*7919) % 200000;

-- Phiên giả cho 3.000 user đầu: cookie = benchtoken<rn> (băm SHA-256 như server).
INSERT INTO sessions(id_hash,user_id,expires_at) SELECT sha256(convert_to('benchtoken'||rn,'UTF8')), id, now() + interval '1 day' FROM uu WHERE rn <= 3000;
ANALYZE;
SELECT 'users' t, count(*) FROM users UNION ALL SELECT 'communities',count(*) FROM communities UNION ALL SELECT 'memberships',count(*) FROM memberships
 UNION ALL SELECT 'questions',count(*) FROM questions UNION ALL SELECT 'answers',count(*) FROM answers UNION ALL SELECT 'comments',count(*) FROM comments
 UNION ALL SELECT 'topics',count(*) FROM topics UNION ALL SELECT 'posts',count(*) FROM posts UNION ALL SELECT 'notifications',count(*) FROM notifications
 UNION ALL SELECT 'review_items',count(*) FROM review_items UNION ALL SELECT 'modlog',count(*) FROM modlog;
