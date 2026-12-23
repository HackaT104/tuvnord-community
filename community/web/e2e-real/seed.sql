-- Dữ liệu GIẢ cho e2e thật. Phiên: cookie __Host-community_session=e2etoken<N> (1=Lan learner A, 2=Mai moderator A, 3=Hoa chỉ ở B).
INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES
 ('00000000-0000-7000-8000-0000000000a1', gen_random_uuid(), 'Nguyễn Thị Lan', 'learner'),
 ('00000000-0000-7000-8000-0000000000a2', gen_random_uuid(), 'Trần Thị Mai',   'learner'),
 ('00000000-0000-7000-8000-0000000000a3', gen_random_uuid(), 'Hoa Lê',     'learner');
INSERT INTO communities(id,kind,lms_ref,slug,name,newcomer_premod_posts) VALUES
 ('00000000-0000-7000-8000-00000000ca01','course','e2e-a','khoa-a','Khóa A – ISO 27001',0),
 ('00000000-0000-7000-8000-00000000cb01','course','e2e-b','khoa-b','Khóa B – Riêng tư',0);
INSERT INTO memberships(community_id,user_id,role,source) VALUES
 ('00000000-0000-7000-8000-00000000ca01','00000000-0000-7000-8000-0000000000a1','member','manual'),
 ('00000000-0000-7000-8000-00000000ca01','00000000-0000-7000-8000-0000000000a2','moderator','manual'),
 ('00000000-0000-7000-8000-00000000cb01','00000000-0000-7000-8000-0000000000a3','member','manual');
INSERT INTO tags(id,community_id,slug,name) VALUES ('00000000-0000-7000-8000-0000000000e1','00000000-0000-7000-8000-00000000ca01','iso27001','ISO 27001');
INSERT INTO categories(id,community_id,slug,name,posting) VALUES ('00000000-0000-7000-8000-0000000000c1','00000000-0000-7000-8000-00000000ca01','chung','Thảo luận chung','everyone');
-- Câu hỏi bí mật của community B (Lan không được thấy).
INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES
 ('00000000-0000-7000-8000-0000000000b9','00000000-0000-7000-8000-00000000cb01','00000000-0000-7000-8000-0000000000a3','Tài liệu mật của khóa B','Nội dung bí mật khóa B','<p>Nội dung bí mật khóa B</p>');
INSERT INTO sessions(id_hash,user_id,expires_at) SELECT sha256(convert_to('e2etoken'||n,'UTF8')), ('00000000-0000-7000-8000-0000000000a'||n)::uuid, now()+interval '1 day' FROM generate_series(1,3) n;
