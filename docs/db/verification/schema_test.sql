\set ON_ERROR_STOP off
\c postgres
DROP DATABASE IF EXISTS comm; DROP ROLE IF EXISTS community_app; DROP ROLE IF EXISTS community_owner;
CREATE ROLE community_owner LOGIN SUPERUSER;  -- chỉ để nạp extension trong bản thử
CREATE ROLE community_app LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE comm OWNER community_owner;
\c comm community_owner
\set ON_ERROR_STOP on
\i /home/user/tuvnord-community/docs/db/schema_draft.sql
GRANT USAGE ON SCHEMA public TO community_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO community_app;
\set ON_ERROR_STOP off
SELECT 'schema loaded: ' || count(*) || ' tables' FROM information_schema.tables WHERE table_schema='public';
-- seed (owner bypasses RLS vì chưa FORCE áp cho owner superuser: dùng SET row_security=off)
SET row_security = off;
INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES
 ('00000000-0000-0000-0000-0000000000a1',gen_random_uuid(),'An (cty X)','learner'),
 ('00000000-0000-0000-0000-0000000000b1',gen_random_uuid(),'Binh (cty Y)','learner'),
 ('00000000-0000-0000-0000-0000000000c1',gen_random_uuid(),'Chi (ca hai)','instructor');
INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES
 ('10000000-0000-0000-0000-000000000001','organization','orgX','cty-x','Cong ty X'),
 ('10000000-0000-0000-0000-000000000002','organization','orgY','cty-y','Cong ty Y');
INSERT INTO memberships(community_id,user_id,role,source) VALUES
 ('10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','member','organization'),
 ('10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000b1','member','organization'),
 ('10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000c1','expert','manual'),
 ('10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000c1','expert','manual');
INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES
 ('20000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000a1','Câu hỏi nội bộ công ty X','Nội dung bí mật của X','<p>x</p>'),
 ('20000000-0000-0000-0000-000000000002','10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000b1','Câu hỏi nội bộ công ty Y','Nội dung bí mật của Y','<p>y</p>');
INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES
 ('30000000-0000-0000-0000-000000000001','20000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-0000000000c1','Trả lời của chuyên gia','<p>a</p>');
RESET row_security;
\c comm community_app
\echo '=== T1: RLS isolation (app role, SET LOCAL app.user_id) ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
 SELECT 'A sees questions:' AS t, count(*) FROM questions;
 SELECT 'A sees Y question? ', count(*) FROM questions WHERE id='20000000-0000-0000-0000-000000000002';
 SELECT 'A sees answers:', count(*) FROM answers; COMMIT;
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000b1';
 SELECT 'B sees questions:', count(*) FROM questions;
 SELECT 'B sees X answer?', count(*) FROM answers; COMMIT;
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000c1';
 SELECT 'C (both) sees questions:', count(*) FROM questions; COMMIT;
\echo '=== T2: no user context -> sees nothing (fail closed) ==='
SELECT 'no app.user_id sees:' , count(*) FROM questions;
\echo '=== T3: write into community you are not a member of (expect RLS error) ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
 INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES (gen_random_uuid(),'10000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-0000000000a1','Tiêu đề thử xâm nhập','x','x'); ROLLBACK;
\echo '=== T4: UPDATE of other community row affects 0 rows ==='
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
 UPDATE questions SET title='HACKED title here' WHERE id='20000000-0000-0000-0000-000000000002'; ROLLBACK;
\echo '=== T5: owner role with FORCE RLS and no user context ==='
\c comm community_owner
SELECT 'owner (superuser) sees:', count(*) FROM questions;
