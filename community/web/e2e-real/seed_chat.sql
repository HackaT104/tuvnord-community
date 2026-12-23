-- Dữ liệu GIẢ cho chat (e2e + ảnh chụp giao diện). Lan = a1 (thành viên), Mai = a2 (điều hành viên).
INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES
 ('00000000-0000-7000-8000-0000000000a4', gen_random_uuid(), 'Trần Văn Bình', 'learner'),
 ('00000000-0000-7000-8000-0000000000a5', gen_random_uuid(), 'Phạm Quốc Dũng', 'learner');
INSERT INTO memberships(community_id,user_id,role,source) SELECT '00000000-0000-7000-8000-00000000ca01', id, 'member', 'manual' FROM users WHERE id::text ~ 'a[45]$';
INSERT INTO sessions(id_hash,user_id,expires_at) SELECT sha256(convert_to('e2etoken'||n,'UTF8')), ('00000000-0000-7000-8000-0000000000a'||n)::uuid, now()+interval '1 day' FROM generate_series(4,5) n;
INSERT INTO channels(id,community_id,slug,name) VALUES
 ('00000000-0000-7000-8000-00000000cc02','00000000-0000-7000-8000-00000000ca01','chuong-3','Chương 3 – Rủi ro'),
 ('00000000-0000-7000-8000-00000000cc03','00000000-0000-7000-8000-00000000ca01','on-thi','Ôn thi cuối khóa');
CREATE FUNCTION pg_temp.msg(t text, who text, ago interval, md text, html text DEFAULT NULL) RETURNS void LANGUAGE sql AS $$
  INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html,created_at)
    SELECT gen_random_uuid(), id, channel_id, community_id, ('00000000-0000-7000-8000-0000000000'||who)::uuid, md, coalesce(html,'<p>'||md||'</p>'), now()-ago FROM chat_topics WHERE title = t;
  UPDATE chat_topics SET last_message_id = (SELECT max(id) FROM chat_messages m WHERE m.topic_id = chat_topics.id), last_message_at = now()-ago WHERE title = t;
$$;
INSERT INTO chat_topics(id,channel_id,community_id,title,created_by,resolved)
  SELECT v.id::uuid, c.id, c.community_id, v.title, ('00000000-0000-7000-8000-0000000000'||v.who)::uuid, v.done
  FROM (VALUES ('00000000-0000-7000-8000-00000000dd01','chuong-3','Câu hỏi bài tập 2','a4',false),
               ('00000000-0000-7000-8000-00000000dd02','chuong-3','Tài liệu tham khảo cho phần đánh giá rủi ro','a2',false),
               ('00000000-0000-7000-8000-00000000dd03','chuong-3','Khác nhau giữa mối đe dọa và điểm yếu?','a5',true),
               ('00000000-0000-7000-8000-00000000dd04','chung','Giới thiệu bản thân','a2',false),
               ('00000000-0000-7000-8000-00000000dd05','on-thi','Lịch ôn tập nhóm','a4',false)) v(id,slug,title,who,done)
  JOIN channels c ON c.slug = v.slug AND c.community_id = '00000000-0000-7000-8000-00000000ca01';
SELECT pg_temp.msg('Giới thiệu bản thân','a2','3 days','Chào cả lớp! Mọi người giới thiệu ngắn về đơn vị và vai trò của mình nhé.');
SELECT pg_temp.msg('Lịch ôn tập nhóm','a4','20 hours','Tối thứ Năm 19:30 mình mở phòng ôn, ai tham gia thì nhắn ở đây.');
SELECT pg_temp.msg('Khác nhau giữa mối đe dọa và điểm yếu?','a5','2 days','Mối đe dọa có phải lúc nào cũng đến từ bên ngoài không ạ?');
SELECT pg_temp.msg('Khác nhau giữa mối đe dọa và điểm yếu?','a2','47 hours','Không, nhân viên thao tác nhầm cũng là mối đe dọa. Điểm yếu là thứ để mối đe dọa đó khai thác được.');
SELECT pg_temp.msg('Tài liệu tham khảo cho phần đánh giá rủi ro','a2','5 hours','Nên đọc ISO/IEC 27005 trước','<p>Nên đọc <strong>ISO/IEC 27005</strong> trước, rồi mới làm bài tập 2.</p>');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a4','25 hours','Bài tập 2 yêu cầu lập danh mục tài sản cho một phòng ban hay cho cả công ty vậy mọi người?');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a2','24 hours 50 minutes','Một phòng ban là đủ.','<p>Một phòng ban là đủ. Danh mục cần tối thiểu:</p><ul><li>Tên tài sản và người sở hữu</li><li>Mức độ quan trọng (C, I, A)</li><li>Vị trí lưu trữ</li></ul>');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a1','50 minutes','Em chọn phòng Kế toán được không ạ?');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a1','49 minutes','Phòng này có cả hồ sơ giấy lẫn phần mềm.');
INSERT INTO chat_read_cursors(user_id,topic_id,last_read_message_id) SELECT '00000000-0000-7000-8000-0000000000a1', id, last_message_id FROM chat_topics WHERE channel_id IN (SELECT id FROM channels WHERE slug IN ('chung','chuong-3'));
SELECT pg_temp.msg('Câu hỏi bài tập 2','a5','30 minutes','Mình cũng đang phân vân chỗ hồ sơ giấy.');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a2','28 minutes','Được','<p>Được nhé Lan. Hồ sơ giấy cũng là tài sản thông tin, xem mục <code>A.5.9</code>:</p><blockquote><p>Danh mục thông tin và các tài sản liên quan khác</p></blockquote>');
SELECT pg_temp.msg('Câu hỏi bài tập 2','a4','12 minutes','Cảm ơn chị Mai, vậy em bổ sung cột hình thức lưu trữ.');
UPDATE memberships SET created_at = now() - interval '30 days' WHERE community_id = '00000000-0000-7000-8000-00000000ca01';
-- Topic dài để thử cuộn / tải tin cũ. Mọi người đã đọc hết.
INSERT INTO chat_topics(id,channel_id,community_id,title,created_by) SELECT '00000000-0000-7000-8000-00000000dd06', id, community_id, 'Nhật ký ôn tập', '00000000-0000-7000-8000-0000000000a4' FROM channels WHERE slug = 'on-thi';
SELECT count(pg_temp.msg('Nhật ký ôn tập', 'a'||(4+(i%7)/6), make_interval(mins => 5000-i*10), 'Ghi chú số '||i||'.')) FROM generate_series(1,230) i;
INSERT INTO chat_read_cursors(user_id,topic_id,last_read_message_id) SELECT u.id, t.id, t.last_message_id FROM chat_topics t, users u WHERE t.title = 'Nhật ký ôn tập' AND u.id::text ~ 'a[12]$';
