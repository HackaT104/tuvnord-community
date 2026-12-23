\set ON_ERROR_STOP off
\c comm community_owner
SET row_security = off;
INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES
 ('20000000-0000-0000-0000-000000000003','10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','Câu hỏi thứ hai của X','n','<p/>');
INSERT INTO categories(id,community_id,slug,name) VALUES ('40000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001','chung','Chung');
INSERT INTO topics(id,community_id,category_id,author_id,title) VALUES ('50000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001','40000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','Topic thử nghiệm');
RESET row_security;
\c comm community_app
\echo '=== T4 recheck: UPDATE other community => rows affected ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
WITH u AS (UPDATE questions SET title='HACKED title here' WHERE id='20000000-0000-0000-0000-000000000002' RETURNING 1) SELECT count(*) AS rows_updated FROM u; ROLLBACK;
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
\echo '=== T6: answer with WRONG community_id for its question (expect FK error) ==='
INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'20000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000a1','nội dung trả lời','x');
ROLLBACK; BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
\echo '=== T7: accept an answer that belongs to ANOTHER question (expect FK error at commit) ==='
INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES ('30000000-0000-0000-0000-000000000009','20000000-0000-0000-0000-000000000003','10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','trả lời câu hai','x');
UPDATE questions SET accepted_answer_id='30000000-0000-0000-0000-000000000001' WHERE id='20000000-0000-0000-0000-000000000003';
COMMIT;
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
\echo '=== T7b: accept an answer of the SAME question (expect OK) ==='
UPDATE questions SET accepted_answer_id='30000000-0000-0000-0000-000000000001' WHERE id='20000000-0000-0000-0000-000000000001'; COMMIT;
\echo '=== T8: vote upsert idempotent; value 0 rejected ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000c1';
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',1) ON CONFLICT (user_id,question_id) DO UPDATE SET value=EXCLUDED.value;
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',1) ON CONFLICT (user_id,question_id) DO UPDATE SET value=EXCLUDED.value;
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',0);
COMMIT;
SELECT 'vote rows for (c1,q1):' AS t, count(*) FROM question_votes WHERE user_id='00000000-0000-0000-0000-0000000000c1';
\echo '=== T9: comment with two parents / zero parents (expect CHECK errors) ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
INSERT INTO comments(id,community_id,question_id,answer_id,author_id,body) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000001','20000000-0000-0000-0000-000000000001','30000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','hai cha');
INSERT INTO comments(id,community_id,author_id,body) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','mồ côi'); ROLLBACK;
\echo '=== T11: reply_to_post_number must be < post_number ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
INSERT INTO posts(id,topic_id,community_id,post_number,reply_to_post_number,author_id,body_md,body_html) VALUES (gen_random_uuid(),'50000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001',1,1,'00000000-0000-0000-0000-0000000000a1','x','x'); ROLLBACK;
