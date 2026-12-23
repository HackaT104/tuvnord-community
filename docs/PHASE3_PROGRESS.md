# PHASE 3 — Tiến độ

## S0 — Nợ Phase 2 và khung (hoàn tất, chờ duyệt để sang S1)

| Hạng mục (PHASE3_PLAN §3) | Trạng thái | Bằng chứng |
|---|---|---|
| Nạp `Actor` từ DB, nối policy vào API | **Xong** | `store::actor::load_actor` (membership còn hạn, sanction theo community/toàn hệ thống, hết hạn kiểm lúc đọc); `services::qa`; `qa_http.rs`: người ở community khác → 404 (đọc và ghi), chưa đăng nhập → 401, readonly → 403 khi ghi nhưng đọc được, hidden chỉ tác giả/mod, mất membership hoặc `valid_to` quá hạn → mất quyền ở request kế tiếp, silence (hết hạn/thu hồi), suspend |
| Rate limit + `Idempotency-Key` vào handler | **Xong** | 429 + `Retry-After` theo user (người khác không bị ảnh hưởng) và theo IP cho `/auth/login`; idempotency: phát lại (200 + `Idempotent-Replayed`), khác nội dung → 422, **12 request đồng thời cùng key → đúng 1 bản ghi**, key tách theo user |
| Markdown → sanitize | **Xong** | `services::markdown` (pulldown-cmark, HTML thô → văn bản, ảnh bị bỏ, ammonia allow-list, rel hardened); 26 payload XSS ở mức đơn vị + 5 qua HTTP kiểm tra HTML lưu trong DB |
| OpenAPI + kiểu TS | **Xong** | `utoipa` → `openapi.json` có test đối chiếu (golden); `web/src/lib/api-types.ts` sinh bằng `openapi-typescript@7.13.0` (ghim bản, chạy qua `npx` vì gói này chưa hỗ trợ peer TS 6); CI kiểm `git diff --exit-code` |
| Outbox | Nối vào tạo câu hỏi | `question.created` chỉ có cho lần tạo thật (không phải replay/lỗi) — test |
| Test RLS cả 7 bảng | **Xong** | `rls_all_tables.rs`: đọc (A full/readonly/B/người ngoài/không user), INSERT chặn (mã 42501) cho B/readonly/người ngoài, UPDATE/DELETE chéo = 0 dòng; **đối chứng dương** cho INSERT/UPDATE ở thành viên full |
| Ghim SHA actions | **Xong (có hạn chế)** | SHA lấy bằng `git ls-remote` tag `v4` hiện tại của checkout/cache/setup-node; tag `v4` là tag trôi, tôi **không xác minh** commit đó là bản mới nhất hay đã được rà soát |
| CI trên GitHub / PG 17 | **Chưa** | vẫn chưa có git repo (D5) |
| LMS client thật | **Chưa (đúng kế hoạch)** | vẫn mock; chờ hợp đồng LMS |
| Tách policy `community_write` | **Không làm** | benchmark cho thấy không tăng tốc |

Tổng kiểm tra cục bộ (PG 16.15): 38 test đạt (domain 10, services 4, store 4+1+1, api 3+7+7+1); clippy `-D warnings`, fmt, `cargo deny` sạch; frontend lint/typecheck/vitest(4) sạch. `cargo audit` (270 crate) không báo gì ngoài 2 ngoại lệ đã ghi trong `.cargo/audit.toml`.

### Hạn chế/ghi chú
- Endpoint câu hỏi mới ở mức tối thiểu (tạo/đọc) để chứng minh nền; chưa có danh sách, trả lời, bình luận, sửa, vote, tag (S2–S3).
- Idempotency đang tính cả request phát lại vào rate limit.
- Giới hạn rate limit (10 câu hỏi/giờ/user, 30 `/auth/login`/phút/IP) là giá trị khởi điểm chưa hiệu chỉnh.
- Test spec so khớp chuỗi `openapi.json`, chưa so route trong router với spec (một route thêm mà quên annotate sẽ không bị bắt).
- IP client chỉ tin `X-Forwarded-For` khi `TRUST_PROXY` được đặt; chưa kiểm với Caddy thật.
- Tiêu đề câu hỏi lưu nguyên dạng văn bản (không sanitize); client phải hiển thị bằng text node.

---
## S1 — Community & membership (hoàn tất, chờ duyệt để sang S2)

| Hạng mục | Trạng thái | Bằng chứng |
|---|---|---|
| Hợp đồng LMS mở rộng (ghi danh, tổ chức, `introspect`) | **Xong ở mức mock/trait** | `services::lms` (trait + kiểu), `MockLms::{exchange, introspect, set_profile}` ký/kiểm HMAC; phụ lục trong `LMS_INTEGRATION.md`. **Chưa xác nhận với LMS thật** |
| Đồng bộ membership khi đăng nhập | **Xong** | `services::community::sync_user` (một transaction): community chung; course tự tạo theo `course_id`; instructor ⇒ moderator; tổ chức; community có tên cập nhật theo LMS; không nhân bản khi đăng nhập lại |
| Đồng bộ định kỳ | **Xong** (hàm + vòng lặp 5 phút trong `main`) | `sync_stale`: khóa advisory **có tranh chấp thật** (test giữ khóa ở phiên khác ⇒ `leader=false`, nhả khóa ⇒ chạy); lỗi S2S (lệch đồng hồ) ⇒ giữ nguyên membership, đếm `failed`; LMS NotFound ⇒ `deleted` + thu hồi phiên |
| Mất ghi danh | **Xong** | hết hạn/gỡ/rời tổ chức ⇒ `readonly` + `member`: vẫn đọc được câu hỏi cũ, ghi ⇒ 403 (test HTTP) |
| Bảo vệ vai trò gán tay (D2) | **Xong** | dòng `source='manual'` (expert) không bị đồng bộ ghi đè |
| Khóa tài khoản LMS | **Xong** | `is_active=false` ⇒ `lms_disabled` + thu hồi phiên ⇒ `/api/me` 401 |
| API | **Xong** | `GET /api/communities` (của tôi, global đứng đầu), `GET /api/communities/{id}` (404 gộp nếu không phải thành viên); suspend toàn hệ thống ⇒ danh sách rỗng |
| UI | **Xong (mức nền)** | Trang chủ liệt kê "Cộng đồng của tôi" (loại, vai trò, chỉ đọc); vitest 5/5; Playwright axe + bàn phím + dấu tiếng Việt 6/6 |
| OpenAPI | **Xong** | bắt được **lỗi trùng `operationId`** (`get_one`) ở lần sinh TS đầu tiên; đã đặt `operation_id` tường minh và thêm test duy nhất |

**Kiểm chứng:** 46 test đạt (PG 16.15); `clippy -D warnings`, `fmt`, `cargo deny`, `cargo audit` sạch. Đã làm **mutation check thủ công**: đảo điều kiện bảo vệ dòng manual và điều kiện hạ cấp thì 3/8 test mới FAIL (khôi phục lại rồi đạt).

**Hạn chế / ghi chú**
- `memberships`/`communities` không có RLS; role `community_app` có thể ghi trực tiếp vào chúng (cần thiết cho đồng bộ khi đăng nhập). Một lỗi trong handler HTTP có thể tạo/sửa membership. Đề xuất cho S9: tách role/hàm SECURITY DEFINER cho đồng bộ.
- Danh sách thành viên community, quản trị community, gán expert bằng giao diện: **chưa có** (S2+/admin).
- Đồng bộ tuần tự từng người (chưa tối ưu); chưa biết tải LMS chịu được.
- Giá trị 5 phút/15 phút/200 người là khởi điểm. Chưa đo.
- `users.org_id` chưa dùng (org_id LMS là chuỗi). Nội dung của người dùng `deleted` chưa được ẩn danh (D4 chờ pháp lý).
- `eprintln`→`tracing` đã sửa; `sync_stale` giữ một kết nối pool trong lúc chạy.

---

## S2 — Q&A lõi (hoàn thành, chờ duyệt)

**Phạm vi đã làm**
- Services: `common.rs` (idempotency dùng chung, quyền sửa/xóa, modlog, validate), `qa.rs` (tạo, đọc, danh sách keyset, sửa, xóa mềm, lịch sử sửa), `answers.rs`, `comments.rs`.
- API (mọi route có `operation_id`, `openapi.json` + `api-types.ts` đã sinh lại): `GET/POST /api/communities/{id}/questions`, `GET/PATCH/DELETE /api/questions/{id}`, `GET /api/questions/{id}/revisions`, `GET/POST /api/questions/{id}/answers`, `PATCH/DELETE /api/answers/{id}`, `GET /api/answers/{id}/revisions`, `GET/POST /api/{questions|answers}/{id}/comments`, `DELETE /api/comments/{id}`.
- Frontend: trang danh sách câu hỏi (phân trang "Xem thêm"), form đặt câu hỏi, trang chi tiết (câu trả lời, bình luận, form trả lời).

**Quy tắc (đề xuất của tôi, chưa có trong spec — cần bạn xác nhận)**
1. Tác giả chỉ tự xóa câu hỏi khi `answer_count = 0`; sau đó chỉ staff (kèm lý do ≥3 ký tự, ghi `modlog`). Tác giả xóa câu trả lời/bình luận của mình luôn được.
2. Sửa của staff trên bài người khác được lưu vết bằng `content_revisions.editor_id`, **không** ghi `modlog` (modlog dành cho remove/hide/close…).
3. Câu hỏi `closed` ⇒ không trả lời, không bình luận, tác giả không sửa (theo policy đã duyệt: Create/EditOwn yêu cầu Open).
4. Bình luận là văn bản thuần 2–600 ký tự (đếm ký tự); client phải render bằng text node.

**Kiểm chứng (kết quả thật)**
- `cargo test --workspace` với PG 16.15: toàn bộ pass, gồm 8 test S2 mới (`qa_s2.rs`): phân trang 5 mục (2/2/1, mới nhất trước, trả lời đẩy câu hỏi cũ lên đầu), ẩn/pending/deleted không lên danh sách, cursor giả/SQL injection ⇒ 422, sửa + 3 revision đúng người, xóa theo vai trò + modlog đúng 1 dòng và idempotent, trả lời: idempotency không tăng đếm, 10 trả lời đồng thời ⇒ `answer_count` = 10, ẩn chỉ tác giả/staff thấy, outbox chỉ phát khi thực sự tạo mới, 15 request × mọi verb từ người ngoài community ⇒ 404 và dữ liệu không đổi.
- Mutation (thủ công, đã khôi phục): bỏ guard "có trả lời thì tác giả không xóa" ⇒ 1 test fail; bỏ tăng `answer_count` ⇒ 4 fail; bỏ kiểm tra `Create` ⇒ 1 fail.
- `clippy -D warnings`, `fmt`, `cargo deny`, `cargo audit` (270 crate, chỉ 2 ignore đã biết) sạch. Frontend: lint, typecheck, vitest 10/10, Playwright+axe 8/8 (3 trang mới × sáng/tối), `npm run build` và `npm audit` sạch.

**Hạn chế / chưa làm (nói thẳng)**
- Tiêu chí "`answers(question_id)` dùng index": **chỉ chứng minh yếu**. Bảng `answers` trên DB benchmark rỗng; `EXPLAIN` với `enable_seqscan=off` cho thấy truy vấn *có thể* dùng `answers_question_idx` và không cần sort đầy đủ, nhưng chưa có số đo trên dữ liệu lớn (để S9).
- Chưa có: sửa/xóa trên UI, hiển thị lịch sử sửa trên UI, sửa bình luận (API không có PATCH comment), tag, vote, accept (S3).
- Bình luận trên câu hỏi `closed` bị chặn — có thể quá chặt so với FS-QA; cần bạn quyết định.
- Idempotency: replay tính vào rate limit (đã biết từ S1); khóa idempotency chưa có TTL dọn.
- Tiêu đề câu hỏi lưu thuần văn bản; frontend đã test không thực thi HTML trong tiêu đề.
- `memberships`/`communities` chưa có RLS (S9); PG 17 và CI vẫn chưa chạy thật (D5 chưa trả lời).
- Chưa kiểm thử trình duyệt thật với backend thật (e2e dùng mock API).

---

## S3 — Vote, đáp án được chấp nhận, tag (hoàn thành, chờ duyệt — checkpoint Q&A hoàn chỉnh)

**Đã làm**
- Domain (`policy.rs`): `can_vote(actor, value, is_author)` và `can_accept(actor, is_question_author)` — thuần, có unit test (11 test domain).
- Services `votes.rs`: `set_vote` (upsert + tính lại `score` = SUM trong cùng transaction, khóa dòng đích `FOR UPDATE` sau khi đã qua kiểm quyền), `my_votes`, `set_accepted`, `list/create/delete_tag`. `questions.tags` + `accepted_answer_id` có trong `QuestionView`; `tags` có trong danh sách; lọc `?tag=slug`; `POST/PATCH` câu hỏi nhận `tags` (tối đa 5, phải thuộc community, trùng được gộp, lỗi thì rollback toàn bộ).
- API mới: `PUT /api/{questions|answers}/{id}/vote` (`{value: 1|-1|0}`, rate limit riêng `vote` 60/phút — giá trị khởi điểm), `GET /api/questions/{id}/my-votes`, `PUT|DELETE /api/questions/{id}/accepted-answer`, `GET|POST /api/communities/{id}/tags`, `DELETE /api/tags/{id}`.
- Xóa câu trả lời đang là đáp án ⇒ tự bỏ chấp nhận. Sự kiện outbox `answer.accepted` chỉ phát khi đáp án thực sự đổi.
- Frontend: nút vote (aria-pressed, bấm lại để hủy), điểm, nút Chấp nhận/Bỏ chấp nhận (hiện cho tác giả câu hỏi), nhãn đáp án, tag trên danh sách/chi tiết, chọn tag khi đặt câu hỏi.

**Quy tắc đề xuất (chưa có trong spec — cần bạn xác nhận)**
1. **Downvote chỉ Expert trở lên** (hệ thống chưa có reputation; spec FS-QA-03 nói "cấu hình"). Member chỉ upvote. Tự vote bị cấm (403).
2. Vote chỉ nhận khi bài đang `open` (câu hỏi) / `visible` (trả lời); câu hỏi `closed` ⇒ 403.
3. Chấp nhận đáp án: tác giả câu hỏi hoặc Expert/Moderator/Admin; câu hỏi `open` hoặc `closed` đều được; chỉ câu trả lời `visible` của đúng câu hỏi (khác câu hỏi ⇒ 404).
4. Tag chỉ Admin community tạo/xóa; xóa tag gỡ khỏi mọi câu hỏi.

**Kiểm chứng (kết quả thật)**
- Toàn bộ `cargo test --workspace` (PG 16.15) pass, gồm 4 test S3 mới: ma trận vote (idempotent, đổi/hủy, tự vote, downvote, readonly, ngoài community, bài đóng/ẩn, my-votes); **12 người × 6 request đồng thời ngẫu nhiên trên cả câu hỏi và câu trả lời ⇒ `score` luôn = SUM(votes)**, và 8 upvote đồng thời của một người ⇒ đúng 1 bản ghi; ma trận accept (403/404/401, thay thế, không accept chéo, xóa ⇒ bỏ accept, outbox 1 lần); tag (quyền, slug sai, trùng 409, ngoài danh sách/community khác/ >5 ⇒ 422 và không để lại câu hỏi, lọc, sửa, xóa).
- Mutation (thủ công, đã khôi phục): bỏ cấm tự vote ⇒ fail; **bỏ khóa `FOR UPDATE` ⇒ test đua fail (race có thật, không chỉ lý thuyết)**; bỏ ràng buộc `question_id` khi accept ⇒ fail; bỏ kiểm tra tag ⇒ fail.
- clippy `-D warnings`, fmt, `cargo deny`, `cargo audit` (2 ignore đã biết) sạch. Frontend: lint, typecheck, vitest 11/11, Playwright+axe 8/8 (gồm vote/tag/đáp án được chấp nhận, sáng/tối), build, `npm audit` sạch.

**Hạn chế (nói thẳng)**
- Chưa có reputation; "property test" là kịch bản đồng thời ngẫu nhiên có seed cố định theo công thức, không phải proptest sinh tổ hợp.
- `question_votes`, `answer_votes`, `tags`, `question_tags` chưa có RLS (chỉ truy cập qua service sau kiểm quyền) — để S9 cùng `memberships`/`communities`.
- UI: không có nút downvote; nút "Chấp nhận" chỉ hiện cho tác giả câu hỏi (Expert/Mod chấp nhận được qua API nhưng chưa có nút); không có UI tạo/xóa tag của Admin; không có trang lọc theo tag.
- Điểm vote không ảnh hưởng thứ tự câu hỏi trong danh sách; câu trả lời sắp theo `score` rồi thời gian — đáp án được chấp nhận chưa được ghim lên đầu.
- Vote rate limit 60/phút chưa hiệu chỉnh; chưa có thông báo cho tác giả khi được accept (chờ S6, sự kiện outbox đã sẵn).
- Gợi ý câu hỏi trùng (FS-QA-07), đóng "trùng lặp" và khôi phục revision chưa làm (S5/S7).
- e2e vẫn dùng mock API; chưa chạy trình duyệt với backend thật. CI chưa chạy (D5).

---

## S4 — Diễn đàn và S5 — Tìm kiếm (hoàn thành, chờ duyệt)

### S4 — Diễn đàn
**Đã làm:** category (2 cấp, mức đăng `everyone|experts|staff`, chỉ Admin tạo), topic + bài đầu tiên trong một transaction, post phẳng có `reply_to_post_number`, sửa/xóa có revision (tác giả xóa ⇒ `deleted`; staff gỡ bài người khác ⇒ `removed` + lý do + modlog), staff ghim/đóng/mở lại topic (lý do bắt buộc, modlog `pin/unpin/close/reopen`, không ghi khi không đổi), like (bộ đếm khớp bảng), bookmark, `my-state`, danh sách topic keyset theo (ghim, hoạt động mới nhất), danh sách post phân trang theo `post_number`. 17 route mới. Domain: `can_post_in_category` (12 unit test).
**Kiểm chứng:** `forum_s4` 6 test — **15 người đăng đồng thời ⇒ `post_number` đúng 1..16 liên tục** và `post_count` = 16; lần đăng lỗi (reply_to sai) không tiêu số; topic đóng từ chối member nhưng staff đăng được; 10 người × 3 like đồng thời ⇒ `like_count` = số bản ghi = 10; 6 admin tạo cùng slug đồng thời ⇒ đúng 1; 13 request × mọi verb từ người ngoài community ⇒ 404 và dữ liệu không đổi. Mutation (đã khôi phục): bỏ khóa topic ⇒ fail; cho đăng vào topic đóng ⇒ fail; bỏ guard bộ đếm like ⇒ fail; bỏ kiểm tra mức đăng ⇒ fail.

### S5 — Tìm kiếm
**Đã làm:** `GET /api/search` (từ khóa + `tag:`, `user:"Tên"`, `is:answered|unanswered`; tối đa 200 ký tự/8 từ; phân trang offset ≤ 200; rate limit 60/phút — khởi điểm) trên câu hỏi, câu trả lời, tiêu đề topic và post; `GET /api/communities/{id}/similar-questions` (pg_trgm `word_similarity`, tiêu đề bỏ dấu). Parser tách khỏi engine; snippet do **server** sinh (khớp không phân biệt dấu/hoa thường, escape toàn bộ, chỉ chèn `<mark>`); UI: trang tìm kiếm, ô tìm trong cộng đồng, gợi ý "có thể đã có người hỏi" khi gõ tiêu đề.
**Kiểm chứng:** `search_s5` 6 test + 4 unit test: "kiem toan" / "KIỂM TOÁN" / "kiểm toan nội bo" đều khớp "kiểm toán nội bộ" trên cả câu hỏi, trả lời, post, topic (**tiêu chí bắt buộc — đã đạt**); gõ `'; DROP…`, `&|!`, `(((` không lỗi; người ngoài/suspend/hết hạn membership không thấy gì (toàn cục) và 404 khi chỉ định community; nội dung hidden/pending/deleted và câu trả lời của câu hỏi bị ẩn không lộ; snippet không chứa HTML thô. Mutation (đã khôi phục): bỏ lọc community ⇒ fail; bỏ kiểm tra trạng thái câu hỏi cha ⇒ fail; bỏ lọc suspend ⇒ fail; bỏ escape ⇒ fail; bỏ unaccent ⇒ fail.
**Đo độ trễ trên API thật** (200k câu hỏi + 200k trả lời + 100k post, `docs/benchmarks/BENCHMARK_S5_SEARCH.md`): từ hiếm **15 ms** (p50), từ cực phổ biến (≈ 50 % dòng khớp — nhân tạo, xấu nhất) **≈ 0,3 s** (toàn cục ≈ 0,5 s), gợi ý trùng 3–9 ms.

### ⚠ Phát hiện lớn từ benchmark — cần bạn quyết định (ADR-016)
Lần đo đầu cho từ hiếm 215 ms và từ phổ biến 1,4 s. `EXPLAIN` chứng minh: **RLS làm planner bỏ hẳn index GIN** (toán tử `@@` không leakproof) — con số "2,5×" ở Phase 2 chỉ là phần nổi. Cách xử lý đã áp dụng: tìm kiếm chạy bằng role riêng `community_search` (SELECT-only, cột giới hạn, **BYPASSRLS**), lọc quyền tường minh trong truy vấn, kèm giới hạn 2000 ứng viên mới nhất mỗi nhánh và tắt prepared statement có tên. **Đánh đổi: đường tìm kiếm không còn lớp RLS dự phòng.** Bù bằng test cô lập, mutation test, test role không ghi được và guard khởi động từ chối role thừa quyền. Nếu bạn không muốn đánh đổi này, không đặt `SEARCH_DATABASE_URL` thì tìm kiếm đi qua RLS (đúng nhưng chậm ≥ 10×).

### Quy tắc đề xuất (chưa có trong spec)
1. `is:answered` = có đáp án được chấp nhận; `is:unanswered` = chưa có câu trả lời nào. `tag:` và `is:` chỉ áp dụng cho Q&A (bỏ qua diễn đàn).
2. Tìm kiếm không trả nội dung `pending/hidden/deleted/removed` **cho bất kỳ ai, kể cả tác giả và staff** (an toàn hơn; staff dùng công cụ kiểm duyệt ở S7).
3. Like: không tự like; chỉ thành viên ghi được; bỏ like luôn được. Topic đóng vẫn cho like/bookmark.
4. Chỉ Admin community tạo category; chưa có sửa/xóa category.

### Hạn chế (nói thẳng)
- Từ phổ biến cực đoan vẫn ≈ 0,3–0,5 s; kết quả của từ khóa khớp > 2000 bản ghi thiên về nội dung mới. Số đo trên dữ liệu nhân tạo, 1 client, PG 16, không gồm mạng, chưa đo ghi/đồng thời.
- Chưa xếp hạng theo "tag" (spec: tiêu đề > tag > nội dung) — tag chỉ dùng để lọc; cú pháp `community:` thay bằng tham số `community_id`.
- Gợi ý trùng lặp chưa có precision/recall; chưa có đóng "trùng lặp" (S7).
- `pre_moderation` của category chưa được áp (S7); chưa sửa tiêu đề topic; chưa có UI sửa/xóa post, quản trị category, ghim/đóng topic (API đã có); không có thông báo (S6).
- `categories`, `post_likes`, `bookmarks` và các bảng vote/tag chưa có RLS (S9). `topics_list_idx` có `category_id` đứng trước ⇒ danh sách topic toàn community (không lọc category) không tận dụng đầy đủ index — chưa đo.
- e2e vẫn dùng mock API; CI chưa chạy (D5 chưa trả lời); PG 17 chưa thử.
- Kiểm tra cuối: 76 test Rust + clippy/fmt/deny/audit sạch; web: lint, typecheck, vitest 16/16, Playwright+axe 10/10 (sáng/tối, gồm 4 trang mới), build, npm audit sạch.

---

## S6 — Thông báo, mention, mức theo dõi (hoàn thành, chờ duyệt)

### Đã làm
- **Pipeline:** mọi sự kiện nghiệp vụ (`question/answer/comment/topic/post.created`, `answer.accepted`) đã ghi outbox trong cùng transaction từ S2–S4. Worker (`services::notify::process_batch`, chạy mỗi 2 s trong `main`, role `community_worker` BYPASSRLS, khóa advisory ⇒ một worker tại một thời điểm) biến sự kiện thành dòng `notifications`. Không đặt `WORKER_DATABASE_URL` ⇒ không sinh thông báo, sự kiện **vẫn nằm trong outbox** (không mất).
- **Loại thông báo:** `answer`, `comment`, `accepted`, `mention`, `topic_reply`, `post_reply`, `watched`, `new_question`, `new_topic`. (Hành động mod và Ask an Expert để S7/sau.)
- **Một người – một thông báo cho mỗi sự kiện**, lấy loại mạnh nhất: mention > accepted > trả lời/bình luận trực tiếp > topic_reply > watched.
- **Gộp (collapse):** thông báo chưa đọc cùng đối tượng gộp thành một dòng có `count` (vd. "3 câu trả lời"); đã đọc thì dòng mới.
- **Mention:** cú pháp `@[Tên](user:UUID)` trong Markdown/bình luận; tối đa 5/nội dung; worker tự phân giải, chỉ thông báo người **đủ điều kiện**. Gợi ý khi gõ `@`: `GET /api/communities/{id}/members/suggest?q=` (2–40 ký tự, tối đa 8 kết quả, chỉ `id` + `display_name`).
- **Mức theo dõi:** `PUT/GET /api/watches/{community|question|topic|tag}/{id}` với `muted|regular|watching`. `watching` thêm người nhận (câu hỏi/chủ đề mới của community hoặc tag; hoạt động mới của câu hỏi/chủ đề); `muted` chặn mọi thông báo của đối tượng đó.
- **API đọc:** `GET /api/notifications` (cursor `before`, `unread=true`), `unread-count`, `POST …/{id}/read`, `POST …/read-all`.
- **Quyền hai lần:** (1) lúc tạo: người nhận phải là thành viên còn hạn, tài khoản active, không bị suspend, không mute; nội dung kích hoạt phải công khai (`visible/open`; pending/hidden/deleted ⇒ không ai nhận); (2) lúc đọc: lọc lại theo membership/suspend và trạng thái đối tượng hiện tại — mất quyền hay bị ẩn ⇒ thông báo biến mất, không lộ tiêu đề.
- **RLS mới (migration 0003):** `notifications` và `watches` chỉ cho chủ sở hữu (`user_id = app_user_id()`), có `FORCE`. Cột `event_id` + unique `(event_id, user_id)` để chống nhân đôi.
- **UI tối thiểu:** trang `/notifications` (lọc chưa đọc, đánh dấu tất cả, tải thêm), chuông + số chưa đọc ở header (poll 60 s), điều khiển mức theo dõi ở câu hỏi và chủ đề. Văn bản thông báo là text thuần (không HTML).
- **Thay đổi hạ tầng:** `store::outbox::dispatch_batch` đổi sang handler nhận sự kiện sở hữu (`FnMut(OutboxEvent) -> Future`) vì closure `async` mượn tham chiếu làm future không `Send` (không `tokio::spawn` được). Test cũ đã chỉnh theo.

### Kiểm chứng
- `notify_s6`: 7 test + 1 unit test (parse mention). Phủ: trả lời/bình luận/accept; gộp 3→1 dòng `count=3`, đã đọc thì tạo dòng mới; phân trang cursor; mention với người ngoài community, readonly (nhận), bị suspend, hết hạn, tự nhắc mình, UUID rác (không lỗi, không retry); ưu tiên một-thông-báo-mỗi-sự-kiện; watch tag/community/câu hỏi, muted chặn kể cả mention; 404 khi theo dõi đối tượng không đọc được; trả lời diễn đàn (`reply_to`) và chủ đề; **mất quyền trước khi worker chạy ⇒ không tạo; mất quyền/ẩn nội dung sau khi đã có ⇒ list và unread rỗng**; RLS: người khác đọc 0 dòng và không INSERT được cho người khác; **worker chết giữa chừng (mô phỏng: xử lý lại toàn bộ outbox) ⇒ dữ liệu y hệt, không nhân đôi, không đếm đôi**; hai worker đồng thời + sự kiện mới ⇒ đúng 4 cho 4 câu trả lời.
- **Mutation (đã khôi phục):** bỏ lọc người nhận hợp lệ ⇒ 3 test fail; bỏ điều kiện `event_id <` của collapse ⇒ test replay fail; bỏ muted ⇒ fail; bỏ kiểm quyền lúc đọc ⇒ fail; bỏ kiểm trạng thái nội dung ⇒ fail; bỏ kiểm đọc-được của `set_watch` ⇒ fail; bỏ loại trừ tác nhân ⇒ lúc đầu **không test nào bắt được** ⇒ đã bổ sung ca tự hỏi-tự đáp + đang theo dõi, và mutation đó giờ làm test fail.
- Tổng: 84 test Rust pass, 0 fail; fmt/clippy/deny/audit sạch. Web: lint, typecheck, vitest 21/21, Playwright + axe 12/12 (sáng/tối, gồm trang thông báo và điều khiển theo dõi), build, npm audit sạch.

### Quy tắc đề xuất (chưa có trong spec — cần bạn xác nhận)
1. `muted` chặn **mọi** thông báo của community/đối tượng, kể cả mention. (Discourse có hành vi tương tự nhưng tôi chưa xác minh chi tiết.)
2. Tác giả chủ đề luôn nhận thông báo khi có bài trả lời mới (`topic_reply`), không cần theo dõi; tác giả câu hỏi nhận khi có câu trả lời/bình luận.
3. Người chỉ-đọc (hết hạn nhưng còn đọc được) vẫn nhận thông báo; người bị suspend/hết membership thì không.
4. Mention gõ tên bằng cú pháp `@[Tên](user:UUID)`; **không** phân giải `@tên` thuần (tên hiển thị không duy nhất). Gợi ý tên là điểm lộ danh sách thành viên: tối thiểu 2 ký tự, tối đa 8 kết quả, rate limit — nhưng một thành viên vẫn dò được tên của thành viên cùng community.
5. Thông báo chưa đọc gộp theo (đối tượng + loại); loại mạnh hơn đến sau ghi đè `type` của dòng gộp.

### Hạn chế (nói thẳng)
- **Mention chỉ được xử lý khi tạo nội dung**, không khi sửa. UI chưa có ô gợi ý `@` (API đã có); bình luận là text thuần nên người dùng thấy token thô `@[Tên](user:…)` cho tới khi S8 render lại; Markdown sanitizer bỏ href `user:` nên trong câu hỏi/câu trả lời chỉ hiện chữ "Tên".
- Chưa có thông báo cho hành động mod, đóng/mở topic, bị silence/suspend (S7); chưa Ask an Expert; không email digest; không đẩy realtime (P4) — UI poll 60 s.
- Không dọn outbox/notifications cũ (S9: retention). Sự kiện lỗi retry tối đa 10 lần rồi nằm lại, chưa có cảnh báo.
- Worker xử lý tuần tự từng người nhận (nhiều truy vấn nhỏ); chưa đo thông lượng (cộng đồng 10k người theo dõi sẽ chậm) — S9 cần benchmark. Người theo dõi cả community nhận thông báo cho từng câu hỏi mới, chưa có giới hạn tần suất.
- Gộp chỉ theo từng đối tượng; không gộp "N câu hỏi mới".
- Hai bảng `notifications`/`watches` đã có RLS; các bảng khác ở danh sách S4/S5 vẫn chưa.
- e2e vẫn mock API; CI chưa chạy (D5); PG 17 chưa thử.

---

## S7 — Moderation (hoàn thành, chờ duyệt)

### Đã làm
- **Báo cáo (flag) + snapshot:** `POST /api/flags/{question|answer|comment|topic|post}/{id}` kèm lý do 3–500 ký tự. Mỗi người báo cáo một lần (lặp lại là idempotent). Mỗi báo cáo lưu **snapshot nội dung lúc báo cáo** trong `flags.snapshot_text`; tác giả sửa bài sau đó không đổi snapshot (có test). API không bao giờ trả danh tính người báo cáo.
- **Tự ẩn:** đủ **3 người báo cáo khác nhau** (hằng cố định, chưa cấu hình được) ⇒ nội dung chuyển `hidden`, modlog `hide` với người thực hiện = **hệ thống** (`actor_id` NULL), mục vẫn nằm trong hàng đợi chờ mod xác nhận. Đếm và ẩn được tuần tự hóa bằng khóa dòng của review item (6 báo cáo đồng thời ⇒ đúng 1 lần ẩn, có test).
- **Hàng đợi duyệt** (`GET /api/communities/{id}/review-queue`, staff): hợp nhất `flag` và `pre_moderation`; hiện lý do, snapshot, nội dung hiện tại, trạng thái hiện tại. Xử lý bằng `POST /api/review-items/{id}/resolve`: flag ⇒ `dismiss` (khôi phục nếu đang tự ẩn) | `remove`; pre_moderation ⇒ `approve` | `reject`. Xử lý lần hai ⇒ 409.
- **Pre-moderation:** nội dung mới ở trạng thái `pending` khi bật `communities.pre_moderation`, hoặc `categories.pre_moderation`, hoặc người dùng chưa đủ N nội dung công khai (`newcomer_premod_posts`, mặc định **0 = tắt**; migration 0004 đặt lại mặc định từ 3 xuống 0). Expert trở lên được miễn. Nội dung `pending`: chỉ tác giả + staff thấy; **không vào danh sách, tìm kiếm, thông báo, bộ đếm câu trả lời**; sự kiện outbox chỉ phát **khi được duyệt**. `PUT /api/communities/{id}/moderation-settings` (chỉ Admin, ghi modlog).
- **Hành động trực tiếp:** `POST /api/moderation/{kind}/{id}` với `hide | remove | restore` (staff, lý do bắt buộc). Tất cả (kể cả flag/pre-mod) đi qua **một hàm `apply`** duy nhất: đổi trạng thái có guard, chỉnh `answer_count`/bỏ accepted, ghi modlog, phát sự kiện — cùng transaction. Khôi phục trả về đúng trạng thái trước đó (`status_before`: câu hỏi đóng ẩn rồi khôi phục vẫn đóng). Topic có thêm trạng thái `hidden`.
- **Silence/suspend:** `POST/GET /api/communities/{id}/sanctions`, `POST /api/sanctions/{id}/revoke`. Thời hạn 1–8760 giờ hoặc không thời hạn; hết hạn được kiểm **lúc đọc**. Chỉ xử lý được người có vai trò **thấp hơn** mình (không tự xử lý, không ngang cấp), người ngoài community ⇒ 404.
- **Modlog:** `GET /api/communities/{id}/modlog` (staff). Mọi hành động mod có dòng modlog trong cùng transaction.
- **Thông báo cho tác giả:** `moderated_hide|remove|restore|approve|reject` qua outbox → worker S6; không lộ danh tính mod, không bị `muted` chặn, vẫn kiểm tra membership/suspend; vẫn hiện sau khi nội dung bị ẩn (là nội dung của chính họ).
- **UI tối thiểu:** nút "Báo cáo" (câu hỏi, câu trả lời, bài diễn đàn), nhãn "Đang chờ duyệt", trang `/c/:id/moderation` (hàng đợi + nhật ký; liên kết chỉ hiện khi API cho phép), văn bản thông báo mới.
- **Sửa policy:** `Action::Moderate` nay yêu cầu **quyền ghi đầy đủ** (trước đây chỉ cần là staff). Moderator `readonly` từng nhận 409 vì RLS chặn ghi; giờ nhận 403 đúng nghĩa.

### Kiểm chứng
- `moderation_s7` 7 test + 1 unit test policy (13/13 domain). Phủ: 3 báo cáo ⇒ ẩn, hệ thống trong modlog; tự báo cáo/chỉ-đọc/người ngoài/lý do ngắn/kind lạ; snapshot bất biến; không lộ người báo cáo; ẩn với người khác nhưng tác giả và mod vẫn thấy; dismiss khôi phục + modlog `hide, dismiss, restore`; remove giảm bộ đếm; hide/remove/restore cả 5 loại nội dung (9 dòng modlog, 4 revert); pending vô hình trong GET/danh sách/tìm kiếm/thông báo; duyệt ⇒ thông báo theo dõi phát đúng lúc đó; từ chối ⇒ thông báo tác giả; topic + bài đầu duyệt cùng lúc; bài pending giữ `post_number`; quy tắc người mới (đếm nội dung **công khai**); silence chặn đăng nhưng vẫn đọc, **hết hạn kiểm lúc đọc**, suspend + thu hồi, không xử lý ngang cấp/cao hơn/chính mình/người ngoài.
- **Tính nguyên tử:** thêm trigger làm mọi INSERT vào `modlog` thất bại ⇒ `hide` và `silence` đều trả 500, **trạng thái không đổi, không có án, không có sự kiện mồ côi**; gỡ trigger ⇒ chạy bình thường.
- **Mutation (đã khôi phục), 11/11 bị test bắt:** tắt tự ẩn; premod luôn false; approve không phát sự kiện; không chỉnh `answer_count`; restore bỏ `status_before`; bỏ ghi modlog; cho tự báo cáo; bỏ kiểm thành viên đích khi sanction; sanction ngang cấp; staff_ctx không kiểm thành viên; bỏ thông báo cho tác giả.
- Tổng: **92 test Rust pass, 0 fail**; fmt/clippy/deny/audit sạch. Web: lint, typecheck, vitest 27/27, Playwright + axe 14/14 (sáng/tối), build, npm audit sạch. (Một lần axe báo tương phản đo giữa lúc nút đang chuyển màu; test chờ hết transition rồi đo lại — không phải lỗi màu tĩnh, nhưng trạng thái hover chưa được đo riêng.)

### Quy tắc đề xuất (chưa có trong spec — cần bạn xác nhận)
1. Ngưỡng tự ẩn = **3 người báo cáo khác nhau**, cho mọi loại nội dung; tự ẩn rồi vẫn chờ mod.
2. Chỉ **thành viên ghi được** mới báo cáo (người chỉ-đọc thì không); không tự báo cáo bài của mình.
3. Mod chỉ xử lý (silence/suspend) người **cấp thấp hơn**; Admin xử lý được Moderator; không ai xử lý Admin hay chính mình. Moderator được cả silence và suspend trong community mình.
4. **Modlog chỉ staff đọc** (Lemmy công khai modlog; tôi chọn kín hơn). Lý do bắt buộc ≥ 3 ký tự.
5. Staff có thể **khôi phục** nội dung `deleted` — kể cả nội dung do chính tác giả xóa (hệ thống không phân biệt hai trường hợp ở câu hỏi/câu trả lời/bình luận).
6. Bình luận **không** qua pre-moderation (plain text ≤ 600 ký tự); sửa nội dung đã duyệt không đưa lại vào hàng đợi.
7. Hàng đợi không hiện danh tính người báo cáo (kể cả với mod).
8. Pre-moderation "người mới" tính theo số nội dung **công khai** của người đó trong community (câu hỏi + trả lời + chủ đề + bài trả lời).

### Hạn chế (nói thẳng)
- **Chưa có RLS cho `review_items`, `flags`, `modlog`, `user_sanctions`** (kiểm quyền ở service). `flags.reporter_id` là dữ liệu nhạy cảm chỉ được bảo vệ bởi lớp service/API. Đã thử hướng RLS: `INSERT … ON CONFLICT DO UPDATE` của thành viên thường xung đột với policy chỉ-staff-đọc; cần hàm `SECURITY DEFINER` — để S9.
- Tác giả **không thấy nội dung pending của mình trong danh sách** (chỉ mở trực tiếp hoặc thấy ngay sau khi gửi); chưa có màn "bài của tôi".
- Chưa có: loại mục `edit` (sửa chờ duyệt), nhận việc (`claimed_by`), sanction toàn hệ thống (`community_id` NULL), đóng "trùng lặp", di chuyển topic, đổi vai trò qua modlog (`role_change` chưa dùng).
- Pre-moderation của **category** chỉ bật được bằng DB (chưa có API/UI); của community bật qua API nhưng chưa có UI.
- Người bị silence/suspend **không được thông báo** và UI chưa hiển thị trạng thái hạn chế/thời điểm hết hạn (wireframe có).
- Báo cáo dùng chung bucket rate limit với vote (60/phút); chưa có chống lạm dụng báo cáo riêng (vd. người báo cáo toàn sai).
- Thông báo `moderated_*` chỉ nói chung chung, không kèm lý do của mod.
- Không có phân trang vô hạn cho danh sách sanction (200 mục gần nhất). Chưa đo hiệu năng hàng đợi lớn.
- Chat (P4) và upload chưa nằm trong phạm vi moderation.
- e2e vẫn mock API; CI chưa chạy (D5); PG 17 chưa thử.

---

## S8 — UI hoàn thiện (hoàn thành, chờ duyệt)

Chỉ thay đổi frontend (không đổi API/DB; Rust giữ nguyên kết quả S7: 92 test pass).

### Đã làm
- **Khung ứng dụng** (`components/Shell.tsx`): landmark `banner`, `navigation` (sidebar cộng đồng), `main`, `contentinfo`; skip link; ô tìm kiếm toàn cục (tìm trong community hiện tại nếu đang ở `/c/:id/*`); phím **`/`** focus tìm kiếm (không cướp phím khi đang gõ); sidebar thành overlay dưới `lg` (nút có `aria-expanded`, **Esc** đóng); mục con (Hỏi & Đáp, Diễn đàn, Kiểm duyệt – chỉ hiện khi API cho phép) chỉ mở cho community hiện tại; nút Đăng xuất (`POST /api/logout`); **focus chuyển vào `main` sau mỗi lần đổi trang**.
- **Trang chủ:** lời chào, thẻ community (vai trò, chỉ đọc, lối tắt Hỏi & Đáp/Diễn đàn), trạng thái tải/lỗi (Thử lại)/rỗng ("Ghi danh một khóa trên LMS…").
- **Danh sách câu hỏi:** skeleton, lỗi + Thử lại, rỗng + lời mời, thống kê điểm/trả lời (✔ kèm chữ), thời gian tương đối tiếng Việt, **lọc theo thẻ** (dùng tham số `tag` sẵn có), "Xem thêm" theo cursor.
- **Chi tiết câu hỏi / Đặt câu hỏi / trả lời:** skeleton + Thử lại, thời gian tương đối, nhãn "Đang chờ duyệt", thông báo sau khi gửi nội dung vào hàng đợi, bộ đếm ký tự, **bản nháp lưu cục bộ** (localStorage, 600 ms sau khi ngừng gõ, xóa khi gửi thành công), nút Hủy.
- **CSS nội dung Markdown** (`.prose-content`): xuống dòng, khối mã cuộn riêng, ảnh/bảng không tràn.
- **Sửa lỗi tìm thấy khi kiểm thử:** ô nhập trong `flex` thiếu `min-w-0` làm tràn ngang ở 320 px (bình luận, tìm kiếm); hai form `role=search` chưa có tên riêng.

### Kiểm chứng (số thật)
- vitest **46/46** (trước 27): khung (landmark, `/`, sidebar, đăng xuất, focus sau đổi trang), lọc thẻ, retry, nháp, `relativeTime`, `useDraft` (kể cả storage lỗi).
- Playwright **56/56**: axe (WCAG 2.0/2.1/2.2 A+AA) trên **9 trang × sáng/tối × desktop 1280/mobile 375 = 36 ca, 0 vi phạm**; reflow 320 px không cuộn ngang trên cả 9 trang; bàn phím (Tab đi qua toàn trang, mọi điều khiển có focus ring ≥ 2 px; sidebar mobile mở bằng phím/Esc đóng; `/` → Enter → tìm trong community hiện tại); nháp sống sót sau reload.
- **Tiếng Việt:** đo canvas — **cả 134 ký tự có dấu (hoa/thường) đều có glyph** trong font đang dùng (không có ô vuông); `line-height` thân bài ≥ 1.5; dữ liệu có "ệ ữ ặ ằ ẫ ơ ư đ Đ" hiển thị đúng (đã xem ảnh chụp).
- lint, typecheck, build, `npm audit` sạch.
- Lỗi gặp khi kiểm thử: 1 ca flaky do test bấm `/` trước khi ô tìm kiếm xuất hiện (ô chỉ có sau `/api/me`) — đã sửa test (không phải lỗi app).

### Hạn chế / chưa làm (nói thẳng)
- **Sắp xếp danh sách** (mới nhất/hoạt động/nổi bật/chưa trả lời), **xem trước Markdown**, **sắp xếp câu trả lời**, **câu hỏi liên quan**, **tag picker tìm kiếm** — wireframe có nhưng **API chưa hỗ trợ** (không có tham số `sort`, không có endpoint preview); tôi không làm giả ở client. Cần quyết định thêm vào backend (S9 hay lát riêng).
- Home chưa có khối "Cần bạn trả lời" / "Hoạt động gần đây" (chưa có API tổng hợp). Sidebar chưa có Chat/Tri thức/Chuyên gia/Quản trị (thuộc P4/P5).
- Nháp **chỉ lưu trên trình duyệt đó** (không đồng bộ, và nằm trong localStorage trên máy dùng chung — cân nhắc xóa khi đăng xuất, chưa làm).
- Trạng thái silence/suspend, hết hạn chưa hiển thị trong ô soạn (cần API trả trạng thái hạn chế của tôi).
- **Axe chỉ bắt được một phần lỗi a11y** (thường ~30–40%). Chưa có: kiểm thử thủ công bằng trình đọc màn hình (NVDA/VoiceOver), zoom 200%/400% thực, hover/active chưa đo tương phản riêng, `forced-colors`. Chưa thể tuyên bố "đạt WCAG AA", chỉ là "không có vi phạm tự động phát hiện được".
- E2E vẫn **mock API**; chưa có e2e chạy web + API + PG thật cùng nhau.
- Font là stack hệ thống (chưa có brand guideline, D/A5); ảnh chụp trong container dùng font dự phòng nên **chưa xác nhận trên Windows/macOS/Android/iOS thật**.
- Chưa kiểm cỡ bundle theo ngân sách (342 kB / 105 kB gzip, chưa đặt ngân sách); chưa đo hiệu năng render danh sách dài.
- CI vẫn chưa chạy (D5); PG 17 chưa thử.

---

## S9 — Hardening Phase 3 (hoàn thành, chờ duyệt)

### Đã làm
1. **RLS cho 4 bảng moderation** (đóng hạn chế S7; migration 0005, ADR trong DATABASE_DESIGN): `review_items`, `flags`, `modlog`, `user_sanctions`. Người báo cáo ghi qua hàm `flag_submit` (SECURITY DEFINER). Test `rls_moderation`: nhiều khẳng định chặn, mỗi khẳng định có đối chứng dương; **6/6 mutation** (bỏ RLS flags, bỏ kiểm actor modlog, bỏ kiểm quyền trong flag_submit, bỏ kiểm `access`, bỏ đọc án của chính mình, giả reporter) đều bị bắt. Hành vi đổi: thành viên thường `resolve`/`revoke` ⇒ **404** thay vì 403 (hai assertion trong `moderation_s7` được cập nhật có chủ đích).
2. **Dữ liệu giả quy mô thực + benchmark API qua HTTP** (`bench/seed_s9.sql`, `reset_db.sh`, `load.mjs`; kết quả `docs/benchmarks/BENCHMARK_S9_API.md`): 200k câu hỏi, 500k câu trả lời, 20k user…; đo 1/16/64 client; đo ghi; đo RAM.
3. **Sửa theo số đo:** (a) quá tải ⇒ 503 + timeout kết nối/câu lệnh (ADR-017, 2 test, đã thử phá); (b) dispatcher outbox 50 ⇒ ≈ 450 sự kiện/s (không có test riêng cho vòng lặp trong `main.rs`).
4. **Rà soát bảo mật theo SECURITY.md** (SECURITY.md §5): test duyệt **toàn bộ route từ openapi.json** — 62/62 route cần phiên đều 401 khi thiếu phiên (trước đó 22 route lộ 422/400: sửa bằng middleware); 35 route ghi × 5 Origin sai đều 403; không lộ chi tiết nội bộ với 8 đầu vào độc; header `no-store`/`nosniff`/`no-referrer`; token phiên không lưu thô. Hai mutation (bỏ middleware, nới Origin) bị bắt. Một test flaky do chính tôi viết (`convert_from` trên byte ngẫu nhiên) đã sửa và chạy lặp 6 lần.

### Kiểm chứng cuối Phase 3 (số thật)
- `cargo test --workspace` (PG 16 thật): **100 pass, 0 fail, 1 ignored** (`search_bench`, chạy tay bằng `--ignored`); fmt, clippy `-D warnings`, `cargo deny`, `cargo audit` sạch.
- Web (không đổi ở S9): lint, typecheck, vitest 46/46, Playwright+axe 56/56, build, `npm audit` 0.
- openapi golden không đổi (không thêm/sửa route).

### TỒN ĐỌNG Phase 3 (đầy đủ, nói thẳng)
**Chưa xác minh được vì thiếu môi trường/quyết định**
- **CI chưa từng chạy** (D5: `community/` chưa là git repo; chưa có repo để chạy workflow). **PG 17 chưa thử** (cluster tạm là PG 16.15). Không có Docker ⇒ chưa thử compose/đóng gói.
- **Hợp đồng SSO với LMS thật chưa xác nhận** (chỉ mock). Không có brand guideline (A5). Chưa có số đo trên **VPS thật**; RAM VPS chưa biết (API ≈ 52 MB đỉnh, PG ≈ 400 MB Pss trong thử nghiệm).
- D7 (11 skill nội bộ) và các câu hỏi mở PRD §12 vẫn chưa được trả lời.

**Hiệu năng**
- Tìm kiếm từ phổ biến: 140 ms/truy vấn, ≈ 26 truy vấn/s bão hòa trên 4 vCPU; từ vựng giả chỉ 64 từ (xấu nhất) — chưa đo trên tiếng Việt thật. Chưa có giới hạn đồng thời tổng hay cache.
- review-queue N+1; `?tag=` chậm gấp 3; chưa soak test; PG chưa tinh chỉnh.

**Bảo mật**
- Chưa pentest/DAST; CSP/HSTS (Caddy) chưa kiểm; chưa chạy secret-scanning trong CI.
- Chưa giới hạn tần suất cho sửa/xóa/watch/bookmark/resolve; báo cáo dùng chung bucket với vote.
- RLS không phủ `sessions`, `idempotency_keys`, `outbox`, `rate_limits`; bảng cấu hình (`communities`, `categories`, `tags`, `memberships`) chỉ dựa vào service/policy.
- Đường tìm kiếm **bỏ RLS có chủ đích** (ADR-016) — một lỗi trong `ELIGIBLE_SQL` sẽ lộ nội dung; được bảo vệ bằng test quyền (S5), không bằng DB.

**Chức năng chưa làm / để lại**
- API/UI: sắp xếp danh sách và câu trả lời, xem trước Markdown, câu hỏi liên quan, khối "Cần bạn trả lời/Hoạt động" ở trang chủ, UI bật pre-moderation cho community/category, hiển thị trạng thái silence/suspend cho chính người dùng, "bài của tôi" (thấy bài pending).
- Moderation: loại review `edit`, nhận việc, án toàn hệ thống, kháng nghị, thông báo cho người bị hạn chế, lý do trong thông báo `moderated_*`.
- Chat (P4), upload, Knowledge Hub, Ask an Expert, đổi vai trò qua modlog — thuộc phase sau.
- Nháp chỉ lưu cục bộ trình duyệt (không xóa khi đăng xuất).
- Chưa kiểm thử a11y thủ công (trình đọc màn hình, zoom 400 %, forced-colors); e2e web vẫn mock API (chưa có e2e web+API+PG).

**Quy tắc đề xuất chưa được xác nhận (S2/S3/S6/S7 — chỉ được trả lời "Duyệt")**: toàn bộ danh sách ở các mục tương ứng trong file này; S7 có 8 quy tắc (ngưỡng tự ẩn 3, chỉ thành viên ghi được báo cáo, thứ bậc sanction, modlog chỉ staff, staff khôi phục được nội dung `deleted`, bình luận miễn pre-mod, ẩn danh người báo cáo, "người mới" đếm nội dung công khai).

---

## KẾT THÚC PHASE 3
Người dùng đã duyệt S9 và kết thúc Phase 3. Phase 3 (S0–S9) đóng; danh sách tồn đọng nằm ở mục S9 phía trên. **Chưa triển khai production** (cần GATE 5 và một phê duyệt riêng). D5 (git repo/CI), D7, các quy tắc đề xuất chưa xác nhận và câu hỏi mở PRD §12 vẫn chưa được trả lời. Chưa bắt đầu Phase 4.
