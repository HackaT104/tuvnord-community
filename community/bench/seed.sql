-- Dữ liệu GIẢ cho benchmark. Chạy bằng superuser trên DB bench đã migrate.
SELECT setseed(0.42);
CREATE TEMP TABLE words AS SELECT * FROM unnest(ARRAY[
 'kiểm','toán','đánh','giá','nội','bộ','quy','trình','chất','lượng','đào','tạo','chứng','nhận','tiêu','chuẩn',
 'an','toàn','thông','tin','rủi','ro','khách','hàng','hệ','thống','quản','lý','tài','liệu','hồ','sơ','kế','hoạch',
 'cải','tiến','liên','tục','năng','lực','nhân','sự','bảo','mật','dữ','liệu','tuân','thủ','pháp','luật','môi','trường',
 'sức','khỏe','nghề','nghiệp','đánh','giá','viên','trưởng','đoàn','phòng','ngừa','khắc','phục','hành','động']) AS w;
CREATE TEMP TABLE wa AS SELECT row_number() OVER () AS i, w FROM words;
CREATE FUNCTION pg_temp.phrase(n int) RETURNS text LANGUAGE sql VOLATILE AS
 $$ SELECT string_agg(w, ' ') FROM (SELECT w FROM wa ORDER BY random() LIMIT n) s $$;

INSERT INTO communities(id,kind,lms_ref,slug,name)
 SELECT gen_random_uuid(), CASE WHEN g=1 THEN 'global' ELSE 'course' END, CASE WHEN g=1 THEN NULL ELSE 'c'||g END, 'c'||g, 'Community '||g
 FROM generate_series(1,50) g;
INSERT INTO users(id,lms_user_id,display_name,role_cache)
 SELECT gen_random_uuid(), gen_random_uuid(), 'User '||g, 'learner' FROM generate_series(1,5000) g;
-- Mọi user ở community toàn cục + 3 course ngẫu nhiên.
INSERT INTO memberships(community_id,user_id,role,source)
 SELECT c.id, u.id, 'member', 'manual' FROM communities c, users u WHERE c.kind='global';
INSERT INTO memberships(community_id,user_id,role,source)
 SELECT DISTINCT ON (u.id, c.id) c.id, u.id, 'member', 'manual'
 FROM users u CROSS JOIN LATERAL (SELECT id FROM communities WHERE kind='course' AND u.id IS NOT NULL ORDER BY random() LIMIT 3) c;
-- 100k câu hỏi: 40% ở community toàn cục, 60% phân bố trên 49 course.
CREATE TEMP TABLE cc AS SELECT id, row_number() OVER (ORDER BY slug) rn, kind FROM communities;
INSERT INTO questions(id,community_id,author_id,title,body_md,body_html,last_activity_at)
 SELECT gen_random_uuid(),
        CASE WHEN random()<0.4 THEN (SELECT id FROM cc WHERE kind='global') ELSE (SELECT id FROM cc WHERE rn = 2 + (g % 49)) END,
        (SELECT id FROM users ORDER BY random() LIMIT 1) ,
        pg_temp.phrase(6 + (g%4)), pg_temp.phrase(40), '<p/>', now() - (g || ' seconds')::interval
 FROM generate_series(1,100000) g;
ANALYZE;
SELECT 'questions' t, count(*) FROM questions UNION ALL SELECT 'memberships', count(*) FROM memberships;
