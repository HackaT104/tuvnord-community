# FUNCTIONAL SPECIFICATION — MVP (P2–P3) và nền tảng realtime (P4)

Phiên bản: 0.1-draft · Ngày: 2026-12-21 · **Chờ phê duyệt Gate 3**
Quy ước: **Evidence** = nơi nghiên cứu hỗ trợ (báo cáo + nhãn). Mọi **giá trị cụ thể** (giới hạn, ngưỡng, TTL) là **Proposed — giá trị khởi điểm, chưa benchmark**, đặt trong cấu hình, không hard-code. Giới hạn độ dài lấy từ Answer (Source-verified) chỉ để tham chiếu.
Mỗi feature có: Reference · Requirements · Flow · UI states · Data · Permission · API · Edge cases · Acceptance (AC) · Rust.
API dùng tiền tố `/api/v1`, lỗi có envelope thống nhất `{code, message, request_id}`, phân trang cursor ký HMAC, `Idempotency-Key` cho POST tạo mới.

---
## A. Identity & Access

### FS-ID-01 SSO từ LMS (F-ID-01)
- **Reference:** Phase 0 §13 (Proposed); Answer `login_required` + OAuth plugin (Source-verified); Lemmy OAuth (Source-verified).
- **Requirements:** (1) Người dùng đã đăng nhập LMS bấm "Community" → LMS tạo code 1 lần (TTL 30–60 s, gắn `state`/`nonce`) → redirect về `/auth/callback`. (2) Community gọi server-to-server `exchange` → nhận `{lms_user_id, name, role, org_id, is_active}`. (3) Upsert `community_users`, tạo **session riêng** (cookie `community_session`, HttpOnly, Secure, SameSite=Lax). (4) Định kỳ `introspect` để cập nhật role/trạng thái. (5) Không lưu mật khẩu; không có token trong URL.
- **Flow:** xem `USER_FLOWS.md` §1.
- **UI states:** đang xác thực (spinner có nhãn), thất bại (code hết hạn/đã dùng → nút "Quay lại LMS"), tài khoản bị khóa (thông báo + liên hệ).
- **Data:** `community_users(id, lms_user_id UNIQUE, display_name, role_cache, org_id_cache, status, last_sync_at)`, `sessions(id_hash, user_id, expires_at, ip, user_agent)`.
- **Permission:** công khai chỉ `/auth/callback`; còn lại cần session.
- **API:** `GET /auth/callback`, `POST /auth/logout`, `GET /api/v1/me`.
- **Edge cases:** code dùng lại; `state` sai (CSRF); đồng hồ lệch; `is_active=false` giữa phiên → thu hồi trong chu kỳ introspect; đăng xuất ở LMS (back-channel logout: Defer).
- **AC:** code dùng lần 2 bị từ chối; session hết hạn khi LMS khóa user trong ≤ chu kỳ introspect; cookie có đủ 3 cờ; không có access token trong log/URL.
- **Rust:** `identity` module; so sánh hằng thời gian cho secret; session lưu hash id, không lưu id thô.

### FS-ID-02 Policy tập trung (F-ID-02)
- **Reference:** Discourse Guardian (Source-verified); Zulip kiểm tra tập trung và trả lỗi giống nhau cho "không tồn tại"/"không có quyền" (Source-verified); Answer kiểm quyền rải rác trong service (Observed, điểm yếu).
- **Requirements:** mọi hành động đi qua `policy::can(actor, action, object)`; mọi **danh sách/tìm kiếm/realtime/notification** dùng **scope SQL** tương đương (lọc trong truy vấn, không lọc sau). Trả 404 khi người dùng không được biết đối tượng tồn tại.
- **Data:** `memberships(user_id, community_id, role, source ENUM(lms_enrollment, org, manual), valid_to)`.
- **Edge cases:** user mất enrollment → membership hết hiệu lực; moderator chỉ có quyền trong community của mình; admin toàn cục.
- **AC:** **bộ test đối kháng**: user A (công ty X) không thấy được community, câu hỏi, kết quả tìm kiếm, thông báo, sự kiện realtime hay permalink của công ty Y; chạy trong CI.
- **Rust:** module `policy` thuần hàm + `VisibleScope` sinh điều kiện SQL; không có truy vấn danh sách nào bỏ qua scope (lint/test kiểm).

---
## B. Communities

### FS-COM-01 Community & membership (F-COM-01)
- **Reference:** Discourse `category_groups` full/create_post/readonly (Source-verified); Lemmy community (Source-verified, bỏ follow remote); Zulip channel (Source-verified).
- **Requirements:** 3 loại: `global`, `course` (tạo tự động từ khóa LMS), `organization`. Membership đồng bộ từ LMS (enrollments/org) qua introspect, có thể thêm tay. Mỗi community có cài đặt: pre-moderation (bật/tắt), ai được hỏi/trả lời/đăng, tag cho phép.
- **UI states:** danh sách "community của tôi" (rỗng: hướng dẫn ghi danh khóa), trang community, không có quyền (404-giống).
- **API:** `GET /communities`, `GET /communities/:id`, `PATCH /communities/:id/settings` (admin/mod).
- **Edge cases:** khóa bị đóng ở LMS; tên khóa đổi; user thuộc nhiều org (câu hỏi mở §12.3).
- **AC:** community khóa xuất hiện trong ≤ 1 chu kỳ đồng bộ sau khi ghi danh; mất quyền khi hủy ghi danh (theo quyết định §12.4).

---
## C. Questions & Answers

Giới hạn khởi điểm (tham khảo Answer): tiêu đề 6–150 ký tự; nội dung ≤65 535; trả lời 6–65 535; bình luận 2–600; ≤5 tag. **Proposed.**

### FS-QA-01 Hỏi câu hỏi (F-QA-01)
- **Reference:** Answer (Runtime-verified API; Source-verified giới hạn); SO (i).
- **Requirements:** tiêu đề + nội dung Markdown + tag (chọn từ danh sách của community) + xem trước phía server; khi gõ tiêu đề gợi ý câu hỏi tương tự (FS-QA-07); lưu nháp tự động (khoảng trống của Answer).
- **Flow:** `USER_FLOWS.md` §2. **UI states:** soạn, xem trước, đang gửi, lỗi (giữ nguyên nội dung), chờ duyệt (FS-MD-02), thành công.
- **Data:** `questions(id, community_id, author_id, title, body_md, body_html, status ENUM(open,closed,deleted,pending,hidden), accepted_answer_id, pinned, created_at, updated_at)` + `question_tags`.
- **Permission:** member của community; bị silence/suspend thì không.
- **API:** `POST /communities/:id/questions`, `GET /questions/:id`, `PATCH`, `DELETE` (soft).
- **Edge cases:** nội dung trùng gửi lại trong cửa sổ ngắn (Answer có chặn trong 5 phút, Runtime-verified); mất mạng khi gửi → `Idempotency-Key`.
- **AC:** HTML không chứa script/handler; gửi lại cùng `Idempotency-Key` không tạo bản sao; câu hỏi của community Y không hiện trong list của user X.
- **Rust:** `qa` module; sanitize bằng allowlist (crate như `ammonia`) — **lựa chọn crate cần ADR**.

### FS-QA-02 Trả lời & FS-QA-05 Bình luận (F-QA-01, F-QA-08)
- Trả lời phẳng (không lồng); bình luận **1 cấp** dưới câu hỏi hoặc câu trả lời, có mention `@user`. Giảng viên/chuyên gia được gắn nhãn "trả lời chính thức" (hiển thị, từ role).
- **Data:** `answers(id, question_id, author_id, body_md, body_html, status, score, created_at)`; `comments(id, parent_type, parent_id, author_id, body, created_at)`. Index `answers(question_id)` (Answer thiếu index này — Runtime-verified).
- **AC:** liệt kê câu trả lời của câu hỏi dùng index; mention chỉ thông báo cho người có quyền thấy bài.

### FS-QA-03 Vote (F-QA-03)
- **Reference:** Answer: ngưỡng rank, cấm self-vote, hủy vote, vote và reputation cùng transaction (Source-verified + Runtime-verified); Lemmy upsert vote (Source-verified).
- **Requirements:** upvote cho mọi member; downvote cần điều kiện (cấu hình, ví dụ reputation tối thiểu hoặc vai trò); cấm vote bài của mình; đổi/hủy vote; **UNIQUE(user_id, target_type, target_id)**; rate limit.
- **Data:** `votes(user_id, target_type, target_id, value, created_at)`; `score` denormalized cập nhật cùng transaction.
- **Edge cases:** hai request đồng thời; vote vào bài đã xóa/đóng; user bị suspend.
- **AC:** đua hai request không tạo 2 bản ghi; `score` luôn bằng tổng `votes` (test thuộc tính).
- **Rust:** `INSERT ... ON CONFLICT DO UPDATE` trong transaction cùng cập nhật score.

### FS-QA-04 Accepted answer (F-QA-02)
- **Reference:** Answer (Source-verified): 1 accepted/câu hỏi, chủ bài hoặc mod; lưu ý service không tự kiểm tác nhân (điểm yếu).
- **Requirements:** tác giả câu hỏi, moderator, hoặc expert của community được accept; chỉ 1 accepted; chọn lại thì thay thế; hiển thị nổi bật và đưa vào Knowledge Hub.
- **AC:** user khác (không đủ quyền) gọi API bị 403/404-giống; đổi accepted cập nhật thông báo cho tác giả câu trả lời.
- **Rust:** kiểm quyền **trong service** (không chỉ ở handler).

### FS-QA-06 Tag (F-QA-05)
- Tag do admin community quản lý; tag có thể gắn với khóa/module LMS; synonym để sau (Defer). Không cho user thường tạo tag tự do ở MVP.
- **AC:** tạo câu hỏi với tag ngoài danh sách bị từ chối.

### FS-QA-07 Trùng lặp & liên quan (F-QA-06)
- Gợi ý khi gõ tiêu đề bằng `pg_trgm` + FTS; mod đóng "trùng lặp" kèm link câu hỏi gốc (Answer `question_link`, Source-verified). Answer's LIKE bị đánh giá yếu; ta không dùng.
- **AC:** tiêu đề gần giống (sai dấu tiếng Việt) trả về gợi ý — **kiểm thử tiếng Việt bắt buộc trước khi chốt** (chưa làm).

### FS-QA-08 Revision (F-QA-07)
- Mọi sửa đổi lưu bản đầy đủ `*_revisions`; người dùng chưa đủ điều kiện "sửa không cần duyệt" tạo revision chờ duyệt.
- **AC:** xem được lịch sử, khôi phục bản cũ do mod.

---
## D. Discussion Forum

### FS-FO-01 Topic & post (F-FO-01, 03, 04, 05)
- **Reference:** Discourse: post phẳng + `reply_to_post_number`; trạng thái topic (Source-verified).
- **Requirements:** `category → topic → post`; trả lời có thể trỏ tới post khác (`reply_to`); hiển thị phẳng ở MVP (nested = Defer); topic có `pinned`, `closed`, `archived`; soft delete tách `deleted` (tác giả) và `removed` (mod) (Lemmy, Source-verified); like, bookmark.
- **Data:** `categories(id, community_id, slug, parent_id≤2 cấp)`, `topics(...)`, `posts(id, topic_id, post_number, reply_to_post_number, author_id, body, status)`, `post_likes`, `bookmarks`.
- **Permission:** theo `category` (`full / create_post / readonly`) như Discourse (Source-verified).
- **AC:** `post_number` liên tục trong topic dưới ghi đồng thời; topic `closed` từ chối post mới (trừ mod).
- **Rust:** cấp `post_number` bằng khóa hàng topic hoặc sequence theo topic (chọn ở ADR).

---
## E. Search

### FS-SR-01 Tìm kiếm (F-SR-01/02)
- **Reference:** Discourse tsvector trọng số A–D + `ts_rank_cd` (Source-verified); Zulip FTS (Source-verified); Answer cú pháp (Source-verified) nhưng cài đặt LIKE (yếu).
- **Requirements:** PostgreSQL FTS + `pg_trgm`; trọng số tiêu đề > tag > nội dung; cú pháp rút gọn `tag:`, `user:`, `is:answered`, `community:`; **luôn lọc theo quyền trong truy vấn**; kết quả hiển thị đoạn trích đã sanitize.
- **Edge cases:** từ khóa tiếng Việt có/không dấu; truy vấn rỗng/quá dài; ReDoS không áp dụng (không dùng regex người dùng).
- **AC:** user chỉ thấy kết quả thuộc community mình; tìm "kiem toan" khớp "kiểm toán" (**chưa kiểm chứng**, là tiêu chí bắt buộc).
- **Rust:** cấu hình FTS `simple` + `unaccent` (**giả thuyết, cần thử nghiệm**); parser cú pháp tách khỏi engine.

---
## F. Notifications

### FS-NT-01 Thông báo in-app (F-NT-01/02)
- **Reference:** Discourse `PostAlerter` (Source-verified: job nền, loại trừ, collapse); Lemmy `notification` (Source-verified).
- **Loại:** trả lời câu hỏi của tôi, được accept, mention, trả lời post của tôi, hành động mod, câu hỏi gửi cho tôi (Ask an Expert).
- **Requirements:** sinh qua **outbox + worker** (không fire-and-forget); gộp thông báo trùng; mức theo dõi `muted / regular / watching`; đánh dấu đã đọc; chỉ tạo cho người **có quyền thấy** đối tượng.
- **Data:** `notifications(id, user_id, type, object_ref, actor_id, read_at, created_at, collapse_key)`, `outbox(id, event, payload, processed_at)`.
- **AC:** worker chết giữa chừng → khởi động lại không mất, không nhân đôi (idempotent); không có thông báo cho người đã mất quyền.

---
## G. Moderation

### FS-MD-01 Flag, review queue, modlog (F-MD-01/04/05)
- **Reference:** Discourse reviewable (Source-verified); Lemmy modlog hợp nhất 21 loại, snapshot nội dung report (Source-verified); Answer queue mặc định trống (Runtime-verified).
- **Requirements:** flag kèm lý do; **snapshot** nội dung lúc report; hàng đợi duy nhất `review_items` (flag, pre-mod, edit chờ duyệt); mod xử lý (đồng ý/bỏ qua/xóa/silence); **mọi hành động ghi `modlog` trong cùng transaction**; auto-hide khi vượt ngưỡng cố định (cấu hình).
- **Data:** `review_items`, `flags`, `modlog(kind, actor, target, reason, is_revert, created_at)`.
- **AC:** hành động mod không có dòng modlog là bug (test); sửa bài sau khi report không đổi snapshot.
- **Điểm chưa xác minh:** công thức điểm flag của Discourse; ta dùng ngưỡng cố định, không bắt chước.

### FS-MD-02 Pre-moderation (F-MD-02)
- Bật theo community hoặc cho user chưa có đủ N bài được duyệt (N cấu hình); bài vào trạng thái `pending`, chỉ tác giả và mod thấy.
- **AC:** bài `pending` không xuất hiện ở list, search, notification, realtime của người khác.

### FS-MD-03 Silence / suspend (F-MD-03)
- Có thời hạn; kiểm `expires_at > now()` **lúc đọc** (không chỉ dựa job dọn, bài học từ Lemmy delay ≤1 giờ). Có lý do và modlog.
- **AC:** hết hạn đúng thời điểm không cần job.

---
## H. Security

### FS-SEC-01 Rate limit (F-SEC-01)
- **Reference:** Discourse RateLimiter sliding window (Source-verified); Answer gần như không có (Runtime-verified).
- Theo **user + IP** và theo hành động (đăng, vote, flag, search, login callback); bucket lưu PostgreSQL (hoặc bộ nhớ + đồng bộ); user mới hạn chế hơn. Trả 429 + `Retry-After`.
- **AC:** vượt hạn mức trả 429; khởi động lại không xóa bucket của hành động nhạy cảm.

### FS-SEC-02 Sanitize & CSP (F-SEC-02/03)
- Markdown → HTML phía server, **allowlist** thẻ/thuộc tính, ép `rel="noopener noreferrer"` cho link ngoài; CSP không `unsafe-inline`; ảnh/avatar chỉ từ origin nội bộ.
- **AC:** bộ test XSS payload (script, `onerror`, `javascript:`, SVG, nested tag) không thực thi; không còn thẻ đóng dư (Answer để lại `</a>` thừa — Runtime-verified).

---
## I. Ask an Expert & Knowledge Hub (Proposed, chưa có tham chiếu trực tiếp)

### FS-EX-01 Ask an Expert (F-EX-01)
- **Requirements (Proposed):** khi hỏi, người dùng có thể "gửi tới chuyên gia" theo tag/khóa; chuyên gia nhận thông báo; câu hỏi vẫn là Q&A công khai trong community; hiển thị trạng thái "đang chờ chuyên gia", "đã có trả lời chính thức". Không cam kết SLA ở MVP; chỉ hiển thị thời gian chờ.
- **Open:** cách gán chuyên gia (§12.2 PRD); có tính phí/giới hạn số câu hỏi?
- **AC:** chuyên gia chỉ nhận câu hỏi thuộc community mình có quyền.

### FS-KH-01 Knowledge Hub (F-KH-01)
- **Requirements (Proposed):** trang tổng hợp **accepted answers** và câu hỏi có điểm cao theo tag/khóa; tìm kiếm trong phạm vi tri thức đã xác nhận; chia sẻ tài liệu (upload) ở P4. Không tạo nội dung riêng ở MVP.
- **AC:** chỉ liệt kê nội dung người dùng có quyền thấy.

---
## J. Nền tảng realtime & chat (P4 — spec sơ bộ)

### FS-CH-01 Channel + topic + unread cursor (F-CH-01/02/03)
- **Reference:** Zulip channel+topic bắt buộc (Source-verified); Zulip unread per-message (Source-verified, **Reject**).
- **Requirements:** tin nhắn thuộc `channel` và `topic`; topic là **bảng có id** (đổi tên không cần bulk UPDATE); unread bằng `read_cursor(user_id, topic_id, last_read_message_id)` + đếm theo topic, mute theo topic/channel; mở topic tại tin chưa đọc đầu tiên.
- **AC:** đếm unread khớp với số tin có id > cursor (test thuộc tính); mute không cộng vào badge tổng.

### FS-CH-02 Giao thức WebSocket (F-CH-04..07, 12)
- **Reference:** Zulip event queue/last_event_id/`/register` (Source-verified); Discourse MessageBus audience phía server (Source-verified, cơ chế resume là **Inferred**); axum chat (Source-verified). Tất cả thông số bên dưới **Proposed, chưa benchmark**.
- **Xác thực:** `POST /api/v1/ws/ticket` (session cookie) → ticket 1 lần, TTL ngắn; kiểm tra `Origin`.
- **Client→server:** `hello{ticket,last_event_id}`, `subscribe{channels}`, `send{channel,topic,body,idempotency_key}`, `ack{event_id}`, `ping`.
- **Server→client:** `event{id, type, payload}` (id tăng đơn điệu), `resync_required`, `pong`, `error{code}`.
- **Resume:** server giữ ring buffer ngắn theo user; `last_event_id` còn trong buffer → replay; ngoài buffer → `resync_required` → client tải snapshot REST rồi đăng ký lại. **Đăng ký kênh trước, đọc snapshot sau**, áp lại event đến trong lúc đọc (Zulip, Source-verified).
- **Phát sau commit:** event ghi vào outbox cùng transaction, hub phát sau commit.
- **Giới hạn:** kích thước message, tần suất gửi, số kết nối/user, hàng đợi gửi có biên (client chậm bị ngắt, không chặn hub).
- **Shutdown:** hub dùng `CancellationToken` + `TaskTracker` riêng, vì axum không theo dõi WebSocket đã nâng cấp (nhận định từ báo cáo Lemmy, Source-verified bởi agent; **chưa kiểm lại độc lập**).
- **AC:** mất mạng 30 s rồi nối lại → không mất, không trùng tin; vượt buffer → `resync_required`; client chậm không làm tăng bộ nhớ vô hạn; user mất quyền kênh không nhận event nữa.
- **Rust:** `chat` module; `tokio::sync::broadcast`/`mpsc` có biên; ADR-004.

---
## K. Truy vết

| Feature | Gate 2 ID | Giai đoạn |
|---|---|---|
| FS-ID-01/02 | F-ID-01/02/03 | P2 |
| FS-COM-01 | F-COM-01 | P3 |
| FS-QA-01..08 | F-QA-01..08 | P3 |
| FS-FO-01 | F-FO-01/03/04/05 | P3 |
| FS-SR-01 | F-SR-01/02 | P3 |
| FS-NT-01 | F-NT-01/02 | P3 |
| FS-MD-01..03 | F-MD-01..05 | P3 |
| FS-SEC-01/02 | F-SEC-01/02/03 | P2 |
| FS-EX-01, FS-KH-01 | F-EX-01, F-KH-01 | P3 (Proposed) |
| FS-CH-01/02 | F-CH-01..12 | P4 |

Chưa có đặc tả chi tiết (Defer): nested replies, typing indicator, DM, email digest, badges, hot/suggested, MCP/AI, upload (P4 sẽ bổ sung).
