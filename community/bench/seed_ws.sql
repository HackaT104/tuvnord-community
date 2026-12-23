-- Dữ liệu GIẢ cho bench WebSocket. Biến psql: n = số người dùng, per = số người mỗi community. Token phiên "load-<i>".
-- last_sync_at ở tương lai: LMS giả không biết các tài khoản này, tác vụ đồng bộ sẽ khóa họ sau 15 phút (đã làm hỏng một lần chạy bền).
INSERT INTO users(id,lms_user_id,display_name,role_cache,last_sync_at) SELECT ('00000000-0000-4002-8000-'||lpad(i::text,12,'0'))::uuid, gen_random_uuid(), 'Người thử '||i, 'learner', now() + interval '2 days' FROM generate_series(0,:n-1) i;
INSERT INTO sessions(id_hash,user_id,expires_at) SELECT sha256(convert_to('load-'||i,'UTF8')), ('00000000-0000-4002-8000-'||lpad(i::text,12,'0'))::uuid, now()+interval '8 hours' FROM generate_series(0,:n-1) i;
INSERT INTO communities(id,kind,lms_ref,slug,name) SELECT ('00000000-0000-4003-8000-'||lpad(c::text,12,'0'))::uuid,'course','c'||c,'c'||c,'c'||c FROM generate_series(0,(:n-1)/:per) c;
UPDATE channels ch SET id = ('00000000-0000-4000-8000-'||right(ch.community_id::text,12))::uuid;
INSERT INTO memberships(community_id,user_id,role,source) SELECT ('00000000-0000-4003-8000-'||lpad((i/:per)::text,12,'0'))::uuid, ('00000000-0000-4002-8000-'||lpad(i::text,12,'0'))::uuid,'member','manual' FROM generate_series(0,:n-1) i;
INSERT INTO chat_topics(id,channel_id,community_id,title,created_by,last_message_id)
  SELECT ('00000000-0000-4001-8000-'||lpad((c*100+k)::text,12,'0'))::uuid, ('00000000-0000-4000-8000-'||lpad(c::text,12,'0'))::uuid, ('00000000-0000-4003-8000-'||lpad(c::text,12,'0'))::uuid, 'Chủ đề '||k, ('00000000-0000-4002-8000-'||lpad((c*:per)::text,12,'0'))::uuid, 0
  FROM generate_series(0,(:n-1)/:per) c, generate_series(0,99) k;
INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html) SELECT gen_random_uuid(), id, channel_id, community_id, created_by, 'mở', '<p>mở</p>' FROM chat_topics;
UPDATE chat_topics t SET last_message_id = m.id FROM chat_messages m WHERE m.topic_id = t.id;
VACUUM ANALYZE;
