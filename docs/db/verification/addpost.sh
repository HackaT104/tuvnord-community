#!/bin/bash
# Mỗi lần gọi: 1 transaction cấp post_number bằng khóa hàng topic rồi chèn post.
psql -U community_app -d comm -qAt <<SQL >/dev/null 2>>/var/tmp/community-pg-test/addpost.err
BEGIN; SET LOCAL app.user_id='00000000-0000-0000-0000-0000000000a1';
WITH n AS (UPDATE topics SET post_count = post_count + 1, last_post_at = now()
           WHERE id='50000000-0000-0000-0000-000000000001' RETURNING post_count)
INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html)
SELECT gen_random_uuid(),'50000000-0000-0000-0000-000000000001','10000000-0000-0000-0000-000000000001',post_count,'00000000-0000-0000-0000-0000000000a1','bài $1','x' FROM n;
COMMIT;
SQL
