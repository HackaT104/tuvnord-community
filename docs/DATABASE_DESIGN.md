# DATABASE DESIGN — Community DB (PostgreSQL)

Phiên bản: 0.1-draft · Gate 4 · **Proposed**. DDL đầy đủ: `docs/db/schema_draft.sql` (32 bảng). Script kiểm chứng: `docs/db/verification/`.

## 1. Nguyên tắc
1. **DB riêng** (`community-db`), không dùng chung instance/database với LMS (Phase 0 §14); dữ liệu người dùng và ghi danh đọc từ view của LMS (ADR-025). Không FK chéo; tham chiếu LMS bằng UUID mềm.
2. **ID:** UUIDv7 sinh ở ứng dụng cho thực thể công khai; `bigint IDENTITY` cho log append-only/khối lượng lớn (`chat_messages`, `outbox`, `modlog`, `notifications`) vì cần cursor đơn điệu.
3. **`text` + `CHECK`** thay `ENUM` (dễ migrate, không `ALTER TYPE`). Giá trị hợp lệ nằm trong DB làm lớp bảo vệ cuối.
4. **Toàn vẹn khai báo:** khóa ngoại phức hợp `(id, community_id)` để bài trả lời/bình luận/post **không thể** thuộc community khác cha của nó; `accepted_answer_id` phải thuộc đúng câu hỏi; `CHECK num_nonnulls = 1` thay cho liên kết đa hình lỏng lẻo.
5. **Cô lập community hai lớp:** policy ở ứng dụng + **Row-Level Security** (ADR-005).
6. **Không `ENUM` quyền trong DB** cho logic phức tạp; quyền là hàm thuần ở `domain::policy`.

## 2. Sơ đồ quan hệ (lõi)

```mermaid
erDiagram
  users ||--o{ memberships : has
  communities ||--o{ memberships : has
  communities ||--o{ questions : scopes
  communities ||--o{ categories : scopes
  questions ||--o{ answers : has
  questions }o--o{ tags : tagged
  questions ||--o{ question_votes : voted
  answers ||--o{ answer_votes : voted
  questions ||--o{ comments : "1 parent"
  answers ||--o{ comments : "1 parent"
  categories ||--o{ topics : has
  topics ||--o{ posts : "post_number"
  posts ||--o{ post_likes : liked
  communities ||--o{ review_items : queue
  review_items ||--o{ flags : evidence
  users ||--o{ notifications : receives
  communities ||--o{ channels : P4
  channels ||--o{ chat_topics : P4
  chat_topics ||--o{ chat_messages : P4
  chat_topics ||--o{ chat_read_cursors : P4
```

## 3. Nhóm bảng

| Nhóm | Bảng | Ghi chú |
|---|---|---|
| Identity | `users`, `sessions`, `user_sanctions` | `lms_user_id UNIQUE`; session lưu **hash** của id, không lưu id thô; sanction kiểm `expires_at` lúc đọc |
| Communities | `communities`, `memberships`, `tags`, `categories` | `kind` global/course/organization; `memberships.valid_to`, `source`, `access` |
| Q&A | `questions`, `answers`, `question_tags`, `question_votes`, `answer_votes`, `comments` | vote: PK `(user, target)` ⇒ không thể trùng; `answers_question_idx` (Answer thiếu index này) |
| Forum | `topics`, `posts`, `post_likes`, `bookmarks`, `content_revisions`, `watches` | `post_number` UNIQUE theo topic; `reply_to_post_number < post_number` |
| Moderation | `review_items`, `flags`, `modlog` | `flags.snapshot_text`; một `review_item` mở cho mỗi đối tượng (partial unique index) |
| Hạ tầng | `notifications`, `outbox`, `rate_limits`, `idempotency_keys` | outbox có `attempts`, `next_attempt_at`; collapse key duy nhất khi chưa đọc |
| Chat (P4) | `channels`, `channel_members`, `chat_topics`, `chat_messages`, `chat_reactions`, `chat_read_cursors` | topic là **bảng** có id; unread = cursor (không một hàng/(user,message)) |

## 4. Tìm kiếm
- Cột `search_tsv` là **generated column** `STORED`, cấu hình `simple` bọc quanh `immutable_unaccent()`; trọng số `A` (tiêu đề), `C` (nội dung); GIN index.
- Gợi ý trùng lặp: GIN `gin_trgm_ops` trên `immutable_unaccent(title)`.
- Hạn chế đã biết: gấp dấu gây **mơ hồ** ("toán" ≈ "toàn"); `simple` **không stemming**. Giảm thiểu đề xuất: xếp hạng cộng điểm khi khớp có dấu (cần thử nghiệm riêng, **chưa làm**).

## 5. Vai trò DB và quyền

| Role | Mục đích | Thuộc tính |
|---|---|---|
| `community_owner` | chạy migration, sở hữu bảng | không dùng ở runtime |
| `community_app` | API runtime | `NOSUPERUSER NOBYPASSRLS`, chỉ DML |
| `community_worker` (đề xuất) | tác vụ nền cần nhìn nhiều community | `BYPASSRLS`, quyền hẹp; **code vẫn kiểm quyền khi tạo thông báo** |

Ứng dụng **kiểm tra khi khởi động** rằng role đang dùng không phải superuser/BYPASSRLS và từ chối chạy nếu sai.

## 6. Migration và vận hành
- SQLx migrations tuần tự; **expand/contract**; không DROP cột trong cùng bản phát hành ngừng dùng nó.
- `cargo sqlx prepare` (metadata offline trong `.sqlx/`) để build không cần DB.
- Pool 5–10 kết nối; mọi truy cập trong transaction ngắn (để `SET LOCAL` có hiệu lực và tự reset).
- Dọn dẹp định kỳ: `sessions`, `rate_limits`, `idempotency_keys` (24 h), `watches` mồ côi.
- Sao lưu: `pg_dump` hằng đêm + **thử restore định kỳ**. ⚠ Phase 0 phát hiện backup của LMS đang không chạy (cron inactive); Community không được lặp lại lỗi đó.
- Chưa thiết kế: partition (chưa cần ở quy mô này), retention nội dung, xóa theo yêu cầu cá nhân (xem PRD §12.5).

## 7. Kết quả kiểm chứng thực nghiệm (PostgreSQL 16.15, cluster tạm)

Môi trường thử khác production dự kiến (PG 17): chỉ dùng tính năng có ở cả hai. Script: `docs/db/verification/`.

| # | Kiểm tra | Kết quả |
|---|---|---|
| 1 | `unaccent` trên tiếng Việt (đ, ư, ơ, dấu chồng) và dạng NFD | **Đạt** ("kiểm toán đánh giá…" → "kiem toan danh gia…") |
| 2 | FTS: truy vấn **không dấu** khớp tiêu đề **có dấu** | **Đạt** (kiem toan → "Làm thế nào để kiểm toán nội bộ…") |
| 3 | Gợi ý trùng lặp `pg_trgm` (gõ không dấu, sai chính tả) | **Đạt**: độ tương đồng 0.84 so với 0.11 và 0.05 |
| 4 | Từ không có trong văn bản không khớp (không stemming) | Đúng như dự kiến (0 kết quả) |
| 5 | GIN index được planner dùng | **Đạt** (đã ép `enable_seqscan=off` vì bảng 3 dòng) |
| 6 | RLS: user X chỉ thấy community X; Y chỉ thấy Y; user ở cả hai thấy cả hai | **Đạt** (1 / 1 / 2) |
| 7 | Không có `app.user_id` ⇒ **0 dòng** (fail closed), kể cả sau các transaction `SET LOCAL` trước đó trên cùng kết nối | **Đạt** |
| 8 | Ghi vào community không phải thành viên | **Bị chặn** (RLS violation) |
| 9 | `UPDATE` hàng của community khác | **0 dòng bị ảnh hưởng** |
| 10 | Superuser với `FORCE RLS` | **Vẫn bỏ qua RLS** (thấy 2) ⇒ ứng dụng không bao giờ dùng role này |
| 11 | Trả lời khai sai `community_id` so với câu hỏi cha (user có quyền ghi cả hai) | **FK phức hợp từ chối** |
| 12 | `accepted_answer_id` trỏ tới câu trả lời của **câu hỏi khác** | **FK từ chối**; cùng câu hỏi thì **OK** |
| 13 | Vote 2 lần bằng `ON CONFLICT` | Đúng **1 dòng**; `INSERT` trần lần 2 ⇒ unique violation; `value=0` ⇒ CHECK |
| 14 | Comment có 2 cha / 0 cha | **CHECK từ chối**; 1 cha hợp lệ OK |
| 15 | `reply_to_post_number` ≥ `post_number` | **CHECK từ chối** |
| 16 | 120 post tạo đồng thời (waves 5 kết nối) cấp `post_number` bằng khóa hàng topic | **Đạt**: 120 số khác nhau 1..120, không lỗi, `post_count`=120 |

**Giới hạn của thực nghiệm (không được hiểu rộng hơn):**
- Dữ liệu 3 dòng cho FTS; **chưa đo hiệu năng** FTS/RLS ở quy mô thật; chi phí RLS (policy gọi hàm) chưa đo.
- Kiểm tra đồng thời chỉ 5 kết nối song song, là kiểm tra **tính đúng**, không phải stress test.
- Mới test vài bảng cho RLS (`questions`, `answers`, `comments`); policy được tạo cho 7 bảng nhưng chưa test từng bảng.
- Policy RLS chỉ cô lập theo **community**; trạng thái `pending/hidden` vẫn do tầng ứng dụng (cần test riêng).
- Chưa test `chat_*`, `review_items`, `notifications`, `outbox` (chỉ nạp được DDL).
- Mới kiểm với role dùng trực tiếp; **chưa kiểm với pool SQLx thật**. Cần test tích hợp trong Rust ở Phase 2.

## Phụ lục S4/S5 (migration 0002 và role tìm kiếm)
- `migrations/0002_search.sql`: `topics.search_tsv` (generated, trọng số A) + GIN; index duyệt theo thời gian `answers_recent_idx`, `posts_recent_idx`, `topics_recent_idx` (partial) phục vụ giới hạn ứng viên của tìm kiếm.
- Role mới `community_search` (`deploy/db/roles.sql`, `grants.sql`): SELECT-only trên questions/answers/topics/posts/memberships/user_sanctions/tags/question_tags và 3 cột của `users` (id, display_name, status). Xem ADR-016.
- Bảng chưa có RLS (kiểm quyền ở service, để S9): `categories`, `post_likes`, `bookmarks`, `question_votes`, `answer_votes`, `tags`, `question_tags`, `memberships`, `communities`.
- `categories` UNIQUE (community_id, parent_id, slug) không bắt trùng khi `parent_id` NULL (NULL ≠ NULL) ⇒ ứng dụng kiểm bằng `IS NOT DISTINCT FROM` dưới advisory lock theo community (có test đua 6 admin).


## Phụ lục S6 (migration 0003)
- `notifications.event_id` (= `outbox.id`) + unique `(event_id, user_id)`: xử lý lại cùng sự kiện không tạo bản sao; collapse chỉ cập nhật khi `event_id` mới hơn. Thêm `count` (số sự kiện gộp).
- RLS `own_rows` (FORCE) trên `notifications` và `watches`: `user_id = app_user_id()`. Worker (`community_worker`, BYPASSRLS) tự kiểm quyền người nhận (thành viên còn hạn, user active, không suspend, không mute).
- Biến môi trường mới: `WORKER_DATABASE_URL` (role `community_worker`); thiếu ⇒ không sinh thông báo, sự kiện giữ nguyên trong outbox.

## Phụ lục S7 (migration 0004)
- `modlog.actor_id` cho phép NULL (= hệ thống, tự ẩn); thêm kind `dismiss`, `setting_change`.
- `topics.status` thêm `hidden`; `questions.status_before`, `topics.status_before` ghi trạng thái công khai trước khi ẩn/gỡ để khôi phục đúng.
- `communities.newcomer_premod_posts` mặc định 0 (tắt), dữ liệu hiện có đặt về 0.
- Nội dung `pending` không phát sự kiện outbox và không tính vào `answer_count`; được duyệt mới phát (cùng transaction với đổi trạng thái).
- Chưa RLS: `review_items`, `flags`, `modlog`, `user_sanctions` (xem PHASE3_PROGRESS S7).

## Phụ lục S9 (migration 0005) — RLS cho bảng moderation
- Hàm `staff_communities(need_write)` (SECURITY DEFINER): community mà người dùng là moderator/admin (`need_write` ⇒ còn phải `access='full'`).
- `review_items`: đọc = staff; INSERT = thành viên ghi được (pre-moderation); UPDATE = staff ghi được; không DELETE.
- `flags`: đọc = staff (qua `review_items` họ thấy); **không** có policy ghi ⇒ ghi chỉ qua `flag_submit()` (SECURITY DEFINER, `reporter_id = app_user_id()`, kiểm `writable_communities()`, giữ khóa hàng review item để tuần tự hóa đếm/tự ẩn).
- `modlog`: đọc = staff; INSERT = thành viên ghi được **và** `actor_id` là chính mình hoặc NULL (hệ thống); không UPDATE/DELETE ⇒ bất biến với role ứng dụng.
- `user_sanctions`: đọc = chính người bị phạt hoặc staff; ghi = staff ghi được trong đúng community; án toàn hệ thống (`community_id` NULL) chỉ worker.
- Cố ý **không** `FORCE ROW LEVEL SECURITY` trên 4 bảng này: chủ bảng và các hàm DEFINER bỏ qua RLS (cần cho `flag_submit`); `community_app` không phải chủ bảng nên bị ràng buộc. Các bảng nội dung khác vẫn FORCE như trước.
- Hệ quả hành vi: thành viên thường gọi `resolve`/`revoke` trên id có thật nay nhận **404** (không thấy mục) thay vì 403 — không lộ sự tồn tại của mục.
- Thông số vận hành mới (không phải DB): `statement_timeout` 10 s (app) / 3 s (search) / 30 s (worker), đặt qua tùy chọn kết nối trong `main.rs`.

## Phụ lục Phase 4 T1 (migration 0006) — chat
- Cột mới: `chat_topics.created_by`, `last_message_at`; `chat_messages.uid`, `channel_id` (FK kép `(topic_id, channel_id, community_id)`); trạng thái thêm `pending`, `hidden`. Bảng mới `chat_channel_prefs`.
- `visible_channels()`: kênh thuộc community thấy được và (công khai | là thành viên kênh | là staff). `admin_communities()`: nơi được tạo/sửa kênh.
- `channels`, `channel_members` ENABLE nhưng **không FORCE** (hàm DEFINER phải đọc được); các bảng chat còn lại FORCE.
- `channel_members` không có policy ghi ⇒ mặc định từ chối cho tới khi có tính năng quản lý thành viên.

## Phụ lục Phase 4 T2 (migration 0007) — realtime
- `outbox_chat_notify`: trigger AFTER INSERT trên `outbox`, `WHEN event_type LIKE 'chat.%'`, phát kênh `chat_events`. Payload chỉ có định danh vì mọi role đều LISTEN được.
- `chat_audience(channel, sessions[], idle)`: SECURITY DEFINER, `REVOKE` khỏi PUBLIC, `GRANT` cho `community_app` trong `grants.sql` (**phải chạy lại grants.sql sau migration này**). Phải khớp với policy REST; test đối chiếu trên 68 người × kênh công khai/private.

## Bổ sung migration 0010 (T6): `attachments`
Một hàng mỗi tệp; nội dung tệp nằm trên đĩa. `target_kind`/`target_id` trỏ tới câu hỏi, câu trả lời, bài diễn đàn hoặc `uid` của tin chat (không có khóa ngoại vì nhiều loại đích; việc dọn coi đích không tồn tại như đã xóa). `purge_after` là giờ dọn, NULL khi đang dùng; `detached` là tác giả đã bỏ ra. RLS: thấy tệp của mình hoặc tệp đã gắn trong cộng đồng của mình (chat theo quyền kênh); chỉ thêm/xóa tệp của chính mình khi chưa đăng.

## Bổ sung migration 0011 (T8)
- `visible_communities`, `writable_communities`, `staff_communities`, `admin_communities`, `visible_channels` chuyển từ `LANGUAGE sql` sang `plpgsql`, **điều kiện giữ nguyên**. Hàm SQL `SECURITY DEFINER` bị lập kế hoạch lại ở mỗi truy vấn; plpgsql giữ kế hoạch theo phiên. Hàm mới dùng trong RLS nên viết theo cách này.
- `rate_limits` là `UNLOGGED`: mất khi database sập (bộ đếm về 0), không nằm trong WAL/replica.
- Index phục vụ dọn định kỳ: `rate_limits(window_start)`, `idempotency_keys(created_at)`, `sessions(expires_at)`, `outbox(processed_at)`.
- `sessions.last_seen_at` chỉ ghi tối đa mỗi phút một lần ⇒ hạn idle 60 phút có thể sớm hơn tối đa 1 phút.

## Bổ sung migration 0012
`users.last_sync_attempt_at`: lần gần nhất hỏi LMS về người này, kể cả khi không áp dụng kết quả; dùng để xếp lượt. `last_sync_at` vẫn là lần áp dụng gần nhất, gồm cả lúc khóa tài khoản.

## Bổ sung migration 0013
`attachments` thêm `scan` (`pending`, `clean`, `infected`, `encrypted`, `unscannable`; mặc định `pending`), `scan_detail` (tên mẫu ClamAV, chỉ để điều tra), `scanned_at` (lần thử gần nhất), `scan_attempts`, `file_gone` (tệp bị chặn đã xóa khỏi đĩa, hàng giữ lại). Ảnh cũ thành `clean`, PDF cũ vào hàng chờ. Role mới `community_scan` chỉ đọc vài cột của `attachments`, ghi kết quả quét và thêm sự kiện vào `outbox`.
**Lưu ý:** bảng có `FORCE ROW LEVEL SECURITY` thì lệnh sửa dữ liệu trong migration không trúng hàng nào và không báo lỗi; phải bỏ FORCE rồi bật lại trong cùng migration.

## Bổ sung migration 0015
`users.avatar` (1–24, NULL = chữ tắt tên): số thứ tự trong bộ ảnh dựng sẵn của giao diện, không nhận ảnh tải lên. Đồng bộ LMS không ghi cột này và không có gì gửi về LMS. `GET /api/avatars` chỉ trả ảnh của người ở chung (hoặc từng ở chung) một cộng đồng đang mở với người xem. `member_count` của cộng đồng đếm lúc đọc: membership còn hạn và tài khoản `active`, gồm cả người chỉ đọc. Thêm ảnh vào bộ thì sửa CHECK này, `services::avatar::COUNT` và `web/src/assets/avatars` cùng lúc.

## Bổ sung migration 0016
`lms_avatars(lms_user_id, avatar)`: ảnh người dùng chọn ở LMS khi chưa có tài khoản Community (ADR-028). Trigger `users_take_lms_avatar` chuyển sang `users.avatar` lúc tài khoản được tạo và xóa dòng tạm, nên mỗi người chỉ có một nơi lưu. Role ứng dụng không đọc được bảng này; `community_avatar` chỉ gọi được `lms_avatar_get`, `lms_avatar_set`. Chỉ thêm, không sửa cột cũ, nên bản trước 0016 vẫn chạy. Dữ liệu cá nhân mới: id LMS và một số từ 1 đến 24, giữ tới khi người đó vào Community hoặc bỏ ảnh.

## Bổ sung migration 0017
Mỗi cộng đồng có sẵn chuyên mục "Thảo luận chung" (`thao-luan-chung`, mọi thành viên đăng được), do trigger `communities_default_category` tạo, giống kênh "Chung" của chat. Cộng đồng có từ trước được thêm nếu chưa có chuyên mục nào mọi thành viên đăng được. Quản trị viên quản lý chuyên mục ở `/categories`: tên không trùng trong một cộng đồng, chỉ xóa được chuyên mục chưa có bài, luôn còn ít nhất một.

## Bổ sung migration 0018
`memberships.source` thêm giá trị `lms_admin`; trigger `users_lms_admin` và `communities_lms_admins` giữ cho quản trị viên LMS là `admin` ở mọi cộng đồng (ADR-029). Đồng bộ ghi danh không ghi đè dòng `lms_admin`. `member_count` không đếm các dòng này, trừ cộng đồng chung.

## Bổ sung migration 0019
`course_covers(lms_ref, hash, mime, bytes, updated_at)`: ảnh bìa khóa học chép từ LMS (ADR-030), mỗi khóa một ảnh, tối đa 4 MB. Không có khóa ngoại tới `communities` vì ảnh có thể tới trước cộng đồng. Không chứa dữ liệu cá nhân nên không có RLS; ảnh vốn công khai ở LMS.

## Bổ sung migration 0020
Chỉ thêm hai hàm. `unread_by_community()` chạy với quyền người gọi (RLS vẫn áp dụng), đếm thông báo và tin nhắn chưa đọc theo cộng đồng của `app.user_id`. `lms_unread(lms_user_id)` (`SECURITY DEFINER`, chỉ `community_avatar` gọi được) trả tổng cho LMS; người chưa có tài khoản hoặc bị khóa thì `0` (ADR-031). Điều kiện đếm phải giống `services::notify` và `services::chat`.
