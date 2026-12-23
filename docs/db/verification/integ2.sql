\set ON_ERROR_STOP off
\c comm community_app
\echo '=== T6 (fixed): user C writes in both; answer says community Y but question is in X (expect FK error) ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000c1';
INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'20000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000c1','nội dung trả lời','x'); ROLLBACK;
\echo '=== T8a: two identical votes via upsert -> exactly one row ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000c1';
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',1) ON CONFLICT (user_id,question_id) DO UPDATE SET value=EXCLUDED.value;
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',1) ON CONFLICT (user_id,question_id) DO UPDATE SET value=EXCLUDED.value; COMMIT;
SELECT 'vote rows:' AS t, count(*) FROM question_votes WHERE user_id='00000000-0000-0000-0000-0000000000c1';
\echo '=== T8b: plain duplicate INSERT without ON CONFLICT (expect unique violation) ==='
INSERT INTO question_votes(user_id,question_id,value) VALUES ('00000000-0000-0000-0000-0000000000c1','20000000-0000-0000-0000-000000000001',-1);
\echo '=== T9a: comment with BOTH parents ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
INSERT INTO comments(id,community_id,question_id,answer_id,author_id,body) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000001','20000000-0000-0000-0000-000000000001','30000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','hai cha'); ROLLBACK;
\echo '=== T9b: comment with NO parent ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
INSERT INTO comments(id,community_id,author_id,body) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','mồ côi'); ROLLBACK;
\echo '=== T9c: valid comment (expect OK, 1 row) ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
INSERT INTO comments(id,community_id,question_id,author_id,body) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000001','20000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','bình luận hợp lệ'); COMMIT;
SELECT 'comments:' AS t, count(*) FROM comments WHERE true;
