# PHASE 4 — Tiến độ

## T0 — Nợ Phase 3 (làm xong phần làm được; CI còn chặn bởi D5)
| Mục kế hoạch §3 | Kết quả |
|---|---|
| (a) CI chạy thật | **CHƯA** — D5 chưa trả lời. Đã thêm job `e2e-real` vào `ci.yml`; YAML parse được nhưng **chưa chạy bao giờ**; PG 17 chưa thử |
| (b) e2e web + API + PG thật | Xong: `npm run e2e:real` (`web/e2e-real/`), 6 test: hỏi→XSS bị lọc→tìm không dấu; trả lời + vote bền vững; cô lập community (UI + API 404); 401 khi chưa đăng nhập; forum; báo cáo→gỡ. Mutation (đưa câu hỏi bí mật sang community của người xem) làm test cô lập fail |
| (c) Giới hạn mọi thao tác ghi | Xong (ADR-018): 120 ghi/60 s/người. Test duyệt toàn bộ route ghi trong `openapi.json`; cookie rác không sinh bucket |
| (d) Giới hạn đồng thời tìm kiếm | Xong (ADR-018): cổng 8, 503 ngay, không trừ hạn mức; có A/B. Hai mutation (bỏ cổng; đặt cổng sau rate limit) bị bắt |
| (e) review-queue N+1; index tag | N+1: gộp truy vấn flags và tên tác giả; `load_target` **vẫn theo từng mục**; **chưa đo lại độ trễ** review-queue. Index tag: **không thêm** (EXPLAIN đã dùng index, 3,9 ms) |
| (f) RLS bảng chat | **Phát hiện lỗ hổng**, xem dưới. Chưa sửa — thuộc T1 |

### Phát hiện: DDL chat (từ Phase 2) thiếu RLS
Thăm dò bằng role `community_app`, user chỉ thuộc community A:
- `chat_messages`, `chat_topics`: **không đọc được** dữ liệu community B (đúng).
- `channels`, `channel_members`, `chat_read_cursors`, `chat_reactions`: **đọc được** dữ liệu community B; **UPDATE** được `chat_read_cursors`; **INSERT** được `channel_members` (tự thêm mình vào channel private của B) và `channels` (tạo channel trong B).
- `is_private` không được policy nào cưỡng chế (policy của `chat_messages` chỉ theo community).
Chưa khai thác được vì chưa có route/mã nào dùng các bảng này. **T1 phải bắt đầu bằng migration 0006** (RLS cho 4 bảng + channel private) kèm test có đối chứng dương.

### Kiểm chứng (PG 16.15 cục bộ)
`cargo test --workspace`: 103 pass, 0 fail, 1 ignored · fmt, clippy `-D warnings`, `cargo deny`, `cargo audit` sạch · vitest 46/46 · Playwright mock 56/56 · e2e thật 6/6 · `npm audit` 0.

### Hạn chế
- e2e thật dùng phiên seed sẵn (cookie gửi bằng header vì `__Host-` cần HTTPS): **không kiểm** luồng SSO, cờ cookie trong trình duyệt, hay Origin/proxy thật (Caddy).
- e2e thật chưa phủ: chấp nhận đáp án, thông báo, pre-moderation, sửa/xóa.
- Chi phí độ trễ của `write_limit` chưa đo riêng.
- `bench/seed_s9.sql` không chứa token hiếm `thuatngu…` (thêm tay ở S9) ⇒ kịch bản `search_rare*` trên DB seed mới sẽ không khớp gì.

---

## T1 — Chat REST (hoàn thành, đã duyệt)

### Đã làm
1. **Migration 0006 — đóng lỗ hổng T0.** RLS cho `channels`, `channel_members`, `chat_reactions`, `chat_read_cursors`, `chat_channel_prefs` (mới); policy của `chat_topics`/`chat_messages` chuyển từ mức community sang mức **kênh** (`visible_channels()`), nên kênh private được DB cưỡng chế. Không ai (kể cả admin) tự thêm mình vào `channel_members` bằng role ứng dụng. Tin nhắn phải mang đúng tác giả. Mỗi community tự có kênh `#chung` (trigger + backfill).
2. **API (15 thao tác):** kênh (liệt kê, tạo, đổi tên/lưu trữ, tắt tiếng), topic (liệt kê, tạo kèm tin đầu, đổi tên/đánh dấu xong, tắt tiếng, đặt con trỏ đã đọc), tin nhắn (liệt kê hai chiều, gửi idempotent, sửa trong 15 phút, xóa mềm), badge tổng.
3. **Kiểm duyệt dùng chung đường S7:** `chat_message` là một `Kind` của `moderation::apply` (báo cáo, tự ẩn khi đủ 3, gỡ/khôi phục, duyệt trước, modlog, thông báo tác giả).
4. **Sự kiện cho T2** đã ghi vào outbox cùng transaction: `chat.message.created`, `chat.message.changed`, `chat.topic.changed`. Chưa có nơi tiêu thụ.

### Hai lỗi thiết kế đã tránh (có test)
- **Sót tin khi ghi đồng thời:** id cấp trước commit, nên tin commit muộn có thể mang id nhỏ hơn con trỏ của người đọc. Mọi đường cấp id khóa hàng topic trước. Bỏ khóa ⇒ test 5 luồng gửi fail.
- **Tin duyệt muộn không bao giờ "chưa đọc":** khi duyệt, tin nhận id mới.

### Hiệu năng truy vấn chưa đọc (5.000 topic, 500.000 tin, 20 community; psql dưới role `community_app`, cache nóng)
| | Bản đầu | Bản hiện tại |
|---|---|---|
| Badge tổng, user đã đọc 98 % topic | ≈ 360–400 ms | ≈ 5–9 ms |
| Badge tổng, user chưa đọc gì | ≈ 350–420 ms | ≈ 2–7 ms |
| Danh sách kênh (1 community, 1 kênh) | chưa đo | ≈ 2–7 ms |
| Trang 51 topic | chưa đo | ≈ 2–12 ms |

Đo thủ công 8 lần mỗi truy vấn, không qua HTTP, không có tải đồng thời. Tải thật đo ở T3.

### Kiểm chứng (PG 16.15 cục bộ)
`cargo test --workspace`: 114 pass, 0 fail, 1 ignored (T1 thêm 11: 10 HTTP, 1 RLS) — **đính chính ở T2: `rls_all_tables` khi đó chạy với lược đồ cũ, xem mục "Đính chính T1" bên dưới** · 16 mutation (6 ở migration, 10 ở service) đều bị bắt · test thuộc tính 150 bước, chạy với 6 seed · fmt, clippy, `cargo deny`, `cargo audit` sạch · vitest 46/46 · Playwright mock 56/56 · e2e thật 6/6 · `npm audit` 0.

### Quy tắc tôi tự đề xuất (cần xác nhận)
1. "Chưa đọc" không tính tin của chính mình; người mới vào không thấy lịch sử cũ là chưa đọc; đếm tối đa 100.
2. Staff của community thấy **mọi kênh private** (nếu không thì không kiểm duyệt được).
3. Staff không sửa được tin của người khác, chỉ ẩn/gỡ kèm lý do.
4. Tin đã xóa/ẩn/gỡ để lại "bia mộ": người khác thấy tên tác giả và trạng thái, không thấy nội dung.
5. Chat tuân theo duyệt trước của community. Topic có tin đầu chờ duyệt thì tên topic cũng ẩn. Tin chat đã công khai được tính vào số bài của "người mới".
6. Kênh lưu trữ: chỉ đọc, không tính vào badge.
7. Giới hạn 30 tin/phút/người; tối đa 100 kênh/community (giá trị khởi điểm).

### Hạn chế
- **Chưa có giao diện chat** (T4); thông báo kiểm duyệt chat tạm dẫn về trang cộng đồng; hàng đợi duyệt không có liên kết "Mở nội dung" cho chat.
- Chưa có realtime (T2), reaction và thông báo mention (T5).
- **Kênh private chưa dùng được**: DB đã cưỡng chế nhưng chưa có API tạo kênh private hay quản lý thành viên (ngoài D8).
- Không lưu lịch sử sửa tin; chỉ có snapshot lúc bị báo cáo.
- Đánh dấu đã đọc cũng tính vào hạn mức 120 lần ghi/phút; client T4 phải gộp lời gọi.
- RLS cho phép thành viên UPDATE tin trong kênh mình thấy (cần cho tự ẩn khi đủ báo cáo); quyền sửa/gỡ theo tác giả chỉ được chặn ở service.
- Migration 0006 thêm cột NOT NULL không có mặc định: chỉ chạy được khi các bảng chat còn rỗng (đúng với hiện tại).

---

## T2 — Hub WebSocket (hoàn thành, đã duyệt)

### Đính chính T1
`sqlx::migrate!` nhúng migration lúc biên dịch và workspace không có `build.rs`, nên ở T1 test cũ `rls_all_tables` không được biên dịch lại và chạy với lược đồ **chưa có 0006**. Với lược đồ đúng nó fail (dữ liệu mồi trùng `#chung`, thiếu cột mới). RLS của sản phẩm không sai: sau khi sửa dữ liệu mồi, mọi khẳng định cũ đều đạt. Đã thêm `build.rs` cho `store` và `api`, kiểm bằng cách thêm migration hỏng ⇒ test đỏ ngay. CI biên dịch sạch nên sẽ không gặp lỗi này, nhưng CI chưa từng chạy (D5).

### Đã làm
- Crate `realtime` (lõi, không phụ thuộc DB): vé, đăng ký, vòng đệm, hàng đợi có biên, tắt máy.
- `POST /api/ws/ticket`, `GET /ws`; giao thức ở `REALTIME_PROTOCOL.md`; quyết định và khác biệt so với thiết kế ở ADR-020.
- Migration 0007: `NOTIFY` từ outbox, `chat_audience` kiểm quyền theo lô.
- Tắt máy có trật tự khi nhận SIGTERM/SIGINT (trước đây tiến trình bị cắt ngang): đóng WebSocket, chờ request, tối đa 15 s.

### Tiêu chí chấp nhận
| Tiêu chí | Bằng chứng |
|---|---|
| Mất mạng 30 s rồi nối lại: không mất, không trùng | Chạy đúng 30 s: 277 tin, 242 qua phát lại, 5 lần đứt TCP, khớp DB cả thứ tự. Bản 1 s nằm trong bộ test thường. Lõi: 300 chuỗi ngẫu nhiên |
| Vượt vòng đệm ⇒ `resync_required` | Vừa khít thì phát lại, dư 1 thì resync; id của epoch khác và id rác cũng resync |
| Client chậm bị ngắt, RAM có biên | Bị cắt sau 35 khung 200 KB (hàng đợi 16), client khác nhận đủ. **RSS chưa đo (T3)** |
| Mất quyền ⇒ ngừng nhận | 7 kiểu mất quyền/phiên đều dừng ngay ở sự kiện kế tiếp; đăng xuất đóng ngay; `chat_audience` khớp REST trên 68 người × 2 loại kênh |
| Tắt máy không treo | Binary thật + SIGTERM khi có WebSocket: client nhận 1012, thoát mã 0 sau ~8 ms |
| Vé dùng lại/hết hạn/Origin sai | Đều bị từ chối |

Ngoài tiêu chí: mất LISTEN (kết nối bị cắt) ⇒ resync rồi hồi phục; LISTEN chết âm thầm ⇒ nhịp tim phát hiện sau 26 s (test `#[ignore]`, chạy tay); commit muộn có `outbox.id` nhỏ hơn vẫn tới, rollback thì không.

### Kiểm chứng (PG 16.15 cục bộ)
`cargo test --workspace`: 133 pass, 0 fail, 2 ignored · `ws_t2` lặp 5 lần không chập chờn · 15/15 mutation bị bắt · fmt, clippy, deny, audit sạch · vitest 46/46 · Playwright mock 56/56 · e2e thật 6/6 · `npm audit` 0.

### Quy tắc tôi tự đề xuất (cần xác nhận)
1. Mở tab chat **không** giữ phiên sống: 60 phút không thao tác qua REST/`send` thì WebSocket cũng đóng.
2. Mở kết nối thứ 6 thì kết nối cũ nhất bị đóng (không từ chối cái mới, để không khóa người vừa rớt mạng).

### Hạn chế
- Chưa đo tải, RAM, độ trễ, số kết nối tối đa (T3); mọi giới hạn là giá trị khởi điểm. Sự kiện được xử lý tuần tự.
- Chưa có giao diện (T4); chưa thử qua Caddy hay trình duyệt thật.
- Phiên hết hạn tự nhiên: kết nối đóng chậm nhất 30 s, nhưng không nhận thêm nội dung trong khoảng đó.
- LISTEN chết âm thầm: tin có thể trễ tới ~26 s rồi client phải tải lại.
- Tạo/đổi tên/lưu trữ/đổi quyền kênh chưa sinh sự kiện: client chỉ biết khi tải lại danh sách kênh.
- Chỉ sự kiện chat đi qua hub; chuông thông báo vẫn poll 60 s.

---

## T3 — Tải hub + RAM (hoàn thành, đã duyệt)
Số đo và cách chạy lại: `benchmarks/BENCHMARK_T3_WS.md`. Quyết định: ADR-021.

- **Chịu được trong môi trường thử:** 2.000 kết nối ở 150 tin/giây, trễ p95 22 ms, RSS 46 MB, không mất khung nào. 5.000 kết nối trong một kênh ở 20 tin/giây: p95 185 ms, RSS 110 MB.
- **Điểm gãy:** giữa 300 và 500 tin/giây, do đường ghi DB.
- **Ba lỗi hiệu năng/bộ nhớ đã tìm ra và sửa** (gom lô + pool riêng, Nagle, bộ đệm TCP của kernel).
- Thêm biến môi trường `WS_MAX_CONNS`. Trần mặc định giữ nguyên.

### Kiểm chứng (PG 16.15 cục bộ)
`cargo test --workspace`: 135 pass, 0 fail, 2 ignored (thêm 2 test: thứ tự khi gom lô, lỗi DB ⇒ resync) · 17/17 mutation bị bắt · fmt, clippy, deny, audit sạch · vitest 46/46 · Playwright mock 56/56 · e2e thật 6/6.

### Hạn chế
Xem mục "Chưa đo" trong báo cáo benchmark. Trần bộ đệm TCP chỉ được kiểm bằng benchmark, chưa có test tự động.

---

## T4 — Giao diện chat (đã làm lại giao diện ba lần theo góp ý, đã duyệt)
Ảnh chụp (dữ liệu giả): `screenshots/T4/`. Mã: `web/src/lib/chatSocket.ts` (kết nối), `web/src/lib/chatState.ts` (trạng thái thuần), `web/src/pages/chat/`.

- **Đường dẫn:** `/c/:id/chat/:channelId?/:topicId?`; `/chat-topics/:id` chuyển hướng từ thông báo và hàng đợi duyệt (đóng hạn chế "tạm dẫn về trang cộng đồng" của T1).
- **Desktop:** kênh và chủ đề xếp chồng trong một cột, hội thoại bên phải. **Mobile:** ba màn. Cộng đồng chỉ có một kênh thì vào thẳng kênh đó.
- **Tin gửi khi mất mạng** nằm trong hàng chờ (sessionStorage, theo người dùng; đăng xuất thì xóa), gửi lại bằng đúng khóa idempotency cũ. Sau khi tải lại trang, tin chưa gửi không tự gửi mà chờ người dùng bấm "Gửi lại".
- **Đã đọc:** chỉ tính khi đang ở cuối hội thoại và tab đang hiện; gửi máy chủ gộp 2 giây/lần.
- **Trình đọc màn hình:** một vùng `status`, gộp tin trong 4 giây thành một câu. Enter khi bộ gõ đang ghép dấu không gửi tin.
- **Sửa kèm:** thời gian dạng text của PostgreSQL được chuẩn hóa trước khi đọc (định dạng cũ không được chuẩn đảm bảo ngoài Chrome), áp cho mọi trang.

### Làm lại lần 1 (thanh bên xanh đặc; phần khung đã được thay ở lần 2)
Toàn ứng dụng đổi sang phong cách ảnh mẫu với màu gốc lấy từ logo TÜV NORD (`DESIGN_SYSTEM.md` §2): thanh bên xanh đặc, dải cộng đồng, danh sách có avatar chữ cái, bong bóng chat, khung hội thoại bo góc.
- **API:** `ChatTopicView` thêm `last_author`, `last_excerpt` (≤ 120 ký tự) cho dòng xem trước. Trả null khi tin cuối bị ẩn/gỡ/xóa/chờ duyệt, kể cả với staff; có test riêng.
- **Lỗi tìm được khi kiểm tra và đã sửa:** trang Kiểm duyệt tràn ngang 4 px ở 320 px; vùng danh sách chủ đề cuộn được khi đang tải mà không có gì để focus (axe). Hai test mock chạy lúc được lúc không do canh thời điểm, đã sửa để chờ đúng phần tử.
- **Khác ảnh mẫu:** ứng dụng phủ kín màn hình thay vì nổi trên nền màu; tin của mình màu xanh thay vì xám; chưa có avatar thành viên ở đầu hội thoại, tệp, ghi âm, emoji vì chưa có tính năng tương ứng.

### Làm lại lần 2: mạng xã hội học tập (phần khung và màu đã được thay ở lần 3; API giữ nguyên)
Theo bộ ảnh mẫu thứ hai: thanh bên sáng, trang chủ là bảng tin, cột phải "Nổi bật", bìa cộng đồng, thẻ bài viết có avatar. Bong bóng chat của lần 1 giữ nguyên.
- **API mới (chỉ đọc):** `GET /api/feed` (gộp câu hỏi và chủ đề diễn đàn của mọi cộng đồng của tôi, lọc theo loại/cộng đồng, phân trang) và `GET /api/feed/highlights` (đang sôi nổi 14 ngày, thẻ nổi bật 90 ngày, thành viên tích cực 30 ngày). Migration `0008_feed.sql` thêm một index.
- **Quyền:** dùng chung một điều kiện "cộng đồng của tôi" với danh sách cộng đồng. RLS chỉ kiểm tra membership nên không chặn người bị đình chỉ hay cộng đồng đã đóng; hai trường hợp này có test riêng.
- **Hiệu năng** (100k câu hỏi, 100k chủ đề, 100k bài, 200k trả lời trong một cộng đồng; PG 16 cục bộ, 10 lần gọi tuần tự): bảng tin p50 8 ms, nổi bật p50 49 ms. Chưa đo đồng thời.
- **"Thành viên tích cực"** đếm số đóng góp công khai, chưa phải điểm uy tín; chưa có cách để thành viên ẩn mình khỏi danh sách (cần quyết định).
- **Không dựng vì chưa có tính năng:** sự kiện, theo dõi người, chia sẻ, ảnh bìa/ảnh đại diện, tham gia nhóm (thành viên đồng bộ từ LMS), trang bảng xếp hạng có huy hiệu.
- **Kiểm chứng:** vitest 69/69, e2e thật 24/24, Playwright mock 56/56, Rust 138 pass/0 fail/2 ignored, lint/typecheck/clippy sạch. Lỗi tìm được và đã sửa: ô chọn mức thông báo tràn 20 px ở 320 px.

### Làm lại lần 3: thanh bên kính mờ, danh sách + chi tiết, ô soạn bài
Theo ảnh mẫu thứ ba và thứ tư. Quy tắc giao diện: `DESIGN_SYSTEM.md` v0.4.
- **Ô soạn bài** mở ngay trên Trang chủ và trang cộng đồng: chọn Câu hỏi/Thảo luận (đổi loại không mất chữ), thẻ hoặc chuyên mục, gợi ý câu tương tự, định dạng Markdown, tự lưu nháp. Dùng chung với `/ask` và `/forum/new`.
- **API:** `FeedItem` thêm `my_vote`, `first_post_id`, `last_reply` (chỉ trả lời công khai, kể cả khi người xem là quản trị); `Highlights` thêm `stats`. Có test không lộ trả lời chờ duyệt/bị ẩn/bị gỡ. Không có migration mới.
- **Hiệu năng** (cùng bộ dữ liệu 500k dòng, 10 lần gọi tuần tự): bảng tin p50 12 ms (trước 8 ms); nổi bật p50 **213 ms** (trước 49 ms) vì đếm tổng 200k bài mỗi lần gọi. Nếu một cộng đồng tiến tới cỡ này thì lưu sẵn bộ đếm.
- **Chưa có:** đính ảnh/tệp trong ô soạn (T6), xem trước Markdown, downvote, sắp xếp bình luận, danh bạ thành viên, trạng thái online.
- **Kiểm chứng:** Rust 139 pass/0 fail/2 ignored, vitest 71/71, Playwright mock 58/58, e2e thật 24/24, clippy/fmt/lint/typecheck sạch, `npm audit` 0.

### Khác wireframe §7
Kênh và chủ đề chung một cột thay vì hai cột (thanh cộng đồng đã chiếm 264 px). Chưa có "● 12 online" (backend chưa có presence). Reaction: xem T5.

### Kiểm chứng (PG 16.15 cục bộ, Chromium)
**Sau khi làm lại:** vitest 65/65 · e2e thật 24/24 · Playwright mock 56/56 · lint/typecheck/clippy sạch · `cargo test --workspace` 136 pass, 0 fail, 2 ignored. Mutation test chưa chạy lại.

Lần đầu: vitest 62/62 (thêm 16) · e2e thật 24/24 (thêm 18, hai trình duyệt + WebSocket + khởi động lại API) · Playwright mock 56/56 · axe sạch ở 5 trạng thái × sáng/tối × desktop/mobile · reflow 320 px và 320×256 · 13/13 mutation bị bắt (một mutation ban đầu sống sót ⇒ thêm test "mất xác nhận") · `cargo test --workspace` 135 pass, 0 fail, 2 ignored (T4 không đổi mã Rust).

### Hạn chế
- Chưa thử Safari, Firefox, điện thoại thật, trình đọc màn hình thật, và chưa qua Caddy.
- Mạng chặn WebSocket: vẫn xem được nội dung nhưng không gửi được tin (chưa có đường dự phòng qua REST).
- Chưa có giao diện tạo/đổi tên/lưu trữ kênh, đổi tên chủ đề, gỡ tin trực tiếp trong chat (dùng "Báo cáo" rồi hàng đợi duyệt).
- Nháp soạn thảo nằm trong localStorage, không xóa khi đăng xuất (giống Q&A/diễn đàn từ S3): cần cân nhắc với máy dùng chung.

## T5 — Reaction và thông báo nhắc tên trong chat (hoàn thành, đã duyệt)
### Đã làm
- **Migration 0009:** `chat_reactions.emoji` chỉ nhận 6 mã (`like, love, laugh, celebrate, thanks, eyes`), thêm `created_at`; RLS chỉ cho thả trên tin đang công khai; `notifications.chat_message_id` và index cho thông báo chat chưa đọc.
- **API:** `PUT`/`DELETE /api/chat-messages/{uid}/reactions/{emoji}` → 204, idempotent theo (người, tin, loại), dùng chung hạn mức với vote. `ChatMessageView.reactions[] = {emoji, count, mine, names (≤ 10)}`; rỗng với tin không còn công khai.
- **Realtime:** không thêm loại sự kiện; reaction phát `chat.message.changed` (chỉ khi có thay đổi thật). `mine` khác nhau theo người, nên lớp dựng JSON dùng chung có thêm mặt nạ 6 bit "tôi đã thả gì".
- **Nhắc tên:** worker xử lý `chat.message.created` (kể cả tin vừa được duyệt). Điều kiện nhận: như mọi thông báo khác, cộng thêm đọc được kênh, không tắt tiếng kênh/chủ đề, chưa đọc tới tin đó. Gộp theo chủ đề. Quyền kiểm lại lúc đọc (RLS của `chat_topics`). Đọc tới tin trong chat thì thông báo tự thành đã đọc.
- **Giao diện:** menu "⋯" có 6 biểu tượng (font hệ thống), hàng reaction dưới bong bóng; gõ `@` + 2 chữ cái để gợi ý tên (không cần dấu, dùng bàn phím được). Ô soạn hiện `@Tên`, cú pháp `@[Tên](user:id)` chỉ dùng khi gửi.

### Quy tắc đang áp dụng (đề xuất, cần xác nhận nếu muốn khác)
1. Tắt tiếng chặn cả nhắc tên, giống Q&A và diễn đàn.
2. Tối đa 5 người được báo trong một tin; sửa tin để thêm tên không báo.
3. Reaction không tạo thông báo cho tác giả.
4. Người chỉ đọc, bị cấm đăng, hoặc kênh lưu trữ: thấy reaction nhưng không thả/bỏ được.

### Lỗi tìm được và đã sửa
- **RUSTSEC-2026-0716** (công bố 22/12/2026): XSS trong `ammonia` 4.2.6, thư viện làm sạch HTML. Nâng lên 4.2.7, thêm 2 payload `set` vào test. Danh sách thẻ cho phép không có SVG/MathML nên nhiều khả năng không bị ảnh hưởng; chưa thử khai thác trên bản cũ.
- Ô soạn bài (T4) đặt con trỏ trễ một khung hình, có thể giật khỏi ô vừa bấm.
- Khối tài khoản trên thanh bên nằm ngoài landmark.
- Test "gửi quá nhanh" đếm khi còn tin đang gửi, đôi lúc trượt.

### Kiểm chứng (PG 16.15 cục bộ, Chromium)
Rust 143 pass/0 fail/2 ignored · vitest 77/77 · e2e thật 26/26 · Playwright mock 58/58 · clippy/fmt/lint/typecheck, `cargo audit`, `cargo deny`, `npm audit` sạch.

**Tải** (2.000 kết nối, 100 người/kênh, 8 s, chạy xen kẽ 2 lượt; "đối chứng" = cùng mã, bỏ truy vấn reaction): không mất khung nào.

| Tin/giây | Đối chứng, trễ p95 | T5, trễ p95 |
|---|---|---|
| 150 | 35 và 41 ms | 34 và 38 ms |
| 300 | 1.562 và 1.968 ms | 1.162 và 1.638 ms |

T5 không làm chậm đo được. Nhưng 300 tin/giây hôm nay vượt ngưỡng ở CẢ HAI bản, trong khi T3 đo 55 ms (T3 đã ghi mức này sát ngưỡng). Chưa tách được do máy hay do phần thêm ở T4 (dòng xem trước chủ đề): cần đo lại ở T8. Lượt có thêm 50 reaction/giây vào một tin, cùng 150 tin/giây: reaction p95 57 ms, tin p95 77 ms.

### Hạn chế
- Gợi ý tên mới có trong chat; Q&A và diễn đàn nhận cú pháp mention nhưng ô soạn chưa có gợi ý.
- Chuông cập nhật mỗi 60 giây hoặc khi tải trang, chưa đẩy tức thì.
- Mỗi reaction chiếm một chỗ trong vòng đệm phát lại (10.000 sự kiện).
- Emoji trông khác nhau tùy hệ điều hành.

## T6 — Tệp đính kèm (hoàn thành, đã duyệt)
### Đã làm
- **Loại tệp (D10):** ảnh PNG/JPEG/WebP/GIF và PDF; ≤ 5 MB/tệp, ≤ 10 tệp/bài, 200 MB/người, 10 GB toàn hệ thống (`UPLOAD_MAX_TOTAL_MB`).
- **API:** `POST /api/communities/{id}/attachments?name=…` (thân là byte của tệp), `GET` và `DELETE /api/attachments/{id}`. Giới hạn 30 lần/10 phút/người.
- **Gắn vào nội dung:** Markdown chứa `![tên](attachment:<id>)`. Khi đăng/sửa, máy chủ kiểm tệp là của người đăng, chưa dùng ở đâu, đúng cộng đồng, rồi mới sinh `<img>`/liên kết. Vì vậy API tạo bài, WebSocket, lịch sử sửa giữ nguyên. Dùng được cho câu hỏi, câu trả lời, bài diễn đàn, tin chat (không có trong bình luận).
- **Xử lý ảnh:** nhận dạng bằng nội dung, đuôi phải khớp; giải mã rồi mã hóa lại (mất EXIF/GPS, dữ liệu nối đuôi); áp chiều xoay EXIF trước khi bỏ; ảnh trên 6 triệu điểm được thu nhỏ; GIF giữ chuyển động, bỏ chú thích. Chặn bom giải nén bằng kích thước khai báo, trước khi cấp phát.
- **Lưu trữ:** `UPLOAD_DIR/<2 ký tự>/<uuid>`, không đuôi, không dùng tên người dùng. Không đặt `UPLOAD_DIR` ⇒ tính năng tắt (503), phần còn lại chạy bình thường.
- **Tải về:** kiểm quyền xem nội dung gốc (và nội dung cha) ở MỖI lần tải; `private, no-cache` + ETag nên trình duyệt giữ bản sao nhưng phải hỏi lại quyền. `nosniff`, `Content-Disposition` (PDF luôn tải xuống), CSP `sandbox`, CORP `same-origin`.
- **Dọn tệp (mỗi giờ, role worker):** tải lên mà không đăng sau 24 giờ; bị bỏ khỏi bài hoặc bài bị xóa/gỡ sau 30 ngày (khôi phục trong hạn thì giữ); tệp mồ côi trên đĩa sau 7 ngày.
- **Giao diện:** nút kẹp giấy, dán, kéo thả ở mọi ô soạn; tệp hiện thành thẻ; nháp giữ cả tệp; ảnh trên 5 MB được thu nhỏ trên máy người dùng. Hàng đợi kiểm duyệt hiện tệp, kể cả tệp tác giả đã bỏ ra.

### Quy tắc đang áp dụng (cần xác nhận nếu muốn khác)
1. Tệp đã xóa vẫn tính vào hạn mức cho tới khi dọn (chống tải lên rồi xóa liên tục).
2. Tác giả bỏ tệp khỏi bài: chỉ tác giả và người duyệt còn xem được, 30 ngày.
3. Mỗi tệp thuộc đúng một bài; đăng lại nơi khác phải tải lên lại. SHA-256 được lưu nhưng chưa dùng để gộp tệp trùng (khác kế hoạch §5: gộp sẽ làm quyền và việc xóa phức tạp hơn).

### Kiểm chứng (PG 16.15 cục bộ, Chromium)
Rust 164 pass/0 fail/2 ignored (thêm 21) · vitest 80/80 · e2e thật 29/29 (thêm 3) · Playwright mock 58/58 · clippy/fmt/lint/typecheck, `cargo audit`, `cargo deny`, `npm audit` sạch. Chưa chạy mutation test cho T6.

**Hiệu năng** (bản release, máy 4 nhân dùng chung, ảnh giả; mỗi loại 3 lần tuần tự):

| Tệp | Thời gian (trung vị) | RAM đỉnh của tiến trình |
|---|---|---|
| JPEG 12 triệu điểm, 4,9 MB | 423 ms | 82 MB |
| JPEG 39 triệu điểm (sát trần) | 507 ms | 170 MB |
| PNG 32 triệu điểm (sát trần) | 219 ms | 211 MB |
| GIF 96 triệu điểm (sát trần) | 649 ms | 83 MB |

20 ảnh 12 triệu điểm cùng lúc: 20/20 thành công trong 8,2 giây, đỉnh 190 MB; API khác lúc đó p95 3 ms. Tải về tệp 4,7 MB: p50 4 ms. Sau tải nặng, tiến trình còn giữ 111 MB (nền 10 MB): xem lại ở T8.

### Lỗi tìm được và đã sửa
- Hơn 16 người tải lên cùng lúc thì bị từ chối ngay (4/20) → giờ chờ lượt tới 30 giây.
- Đọc tệp theo khúc 4 KB làm tải về mất 35 ms → 64 KB, còn 4 ms.
- Từ T4: tên nút "Hữu ích" cho trình đọc màn hình không khớp chữ hiển thị (WCAG 2.5.3).

### Hạn chế
- ~~PDF chưa quét virus (D11)~~: đã có trình quét, xem mục "Quét virus PDF" bên dưới.
- Bỏ hồ sơ màu ICC: ảnh chụp dải màu rộng có thể nhạt đi chút ít. WebP/PNG động chỉ còn khung đầu. HEIC không nhận.
- Chưa có ảnh thu nhỏ riêng: danh sách và thẻ xem trước tải ảnh đầy đủ.
- Chưa có chỗ xem/quản lý dung lượng đã dùng. Chưa có giao diện sửa câu hỏi/câu trả lời/bài diễn đàn (API có), nên ngoài chat chưa bỏ tệp khỏi bài đã đăng được.
- Đổi trang trong 0,6 giây sau khi tệp tải xong thì nháp có thể chưa kịp lưu tệp đó.
- **Khi triển khai (P6):** tạo `UPLOAD_DIR` ngoài web root, `ReadWritePaths` hẹp; sao lưu cùng database; proxy phải cho thân ≥ 5 MB và thời gian ≥ 120 giây ở route tải lên. Chưa thử qua Caddy.

## T8 — Gia cố Phase 4 (hoàn thành, đã duyệt)
### Đã làm
- **Chi phí mỗi tin chat** (migration 0011, ADR-022): p95 ở 300 tin/giây từ 43–873 ms xuống 7–9 ms.
- **Chạy bền 62 phút:** 14,8 triệu khung chat không mất khung nào, 0 lỗi 5xx, RAM đứng yên ở 198 MB. Số liệu: `benchmarks/BENCHMARK_T8_SOAK.md`. Lần chạy đầu không hợp lệ, đã chạy lại.
- **Bảo mật:** sửa 4 cách một người có thể làm nghẽn máy chủ; dọn dữ liệu hết hạn mỗi giờ; thử tệp và Markdown hỏng. Bảng bằng chứng: `SECURITY.md` §6.
- **CSP** dự kiến cho Caddy chạy được với giao diện thật (Chromium).

### Kiểm chứng (PG 16.15 cục bộ, Chromium)
Rust 170 pass/0 fail/2 ignored · vitest 80/80 · e2e thật 30/30 · Playwright mock 58/58 (57 đạt ở lần chạy đầy đủ; test còn lại tự chèn CSS nên bị CSP chặn, đã sửa test và chạy lại đạt) · clippy/fmt/lint/typecheck, `cargo audit`, `cargo deny`, `npm audit` sạch. Chưa chạy mutation test cho T6 và T8. CI chưa từng chạy (D5).

### Tồn đọng Phase 4
**Chặn go-live**
1. ~~Quét virus PDF (D11).~~ Mã xong, CI xanh 2026-12-23; còn đo và chạy thử trên staging (`PHASE5_STAGING_PLAN.md`).
2. ~~CI và PostgreSQL 17 chưa chạy lần nào (D5).~~ Xong 2026-12-23: 4/4 nhóm CI đạt trên PostgreSQL 17 (Rust 176 pass/0 fail/2 ignored, vitest, e2e giả lập 58, e2e thật 30, deny + audit). Lượt đầu hỏng cả hai nhóm e2e vì `vite preview` nghe ở `::1`; đã cố định 127.0.0.1. Số đo hiệu năng vẫn là của PG 16.
3. ~~LMS trả nhầm "không tìm thấy" hàng loạt thì khóa 200 người mỗi 5 phút.~~ Đã xử lý: xem mục "Tự dừng khóa tài khoản" bên dưới. Còn lại: nối cảnh báo từ log tới người trực.
4. Đồng bộ LMS: 2.000 người mất khoảng 50 phút một vòng, nên thu hồi quyền ở LMS có thể trễ chừng đó. Cần chốt mức trễ chấp nhận được.
5. Pentest; thử qua Caddy/TLS (thân 5 MB, 120 giây, WebSocket); Safari và Firefox.

**Nên làm**
- `notifications` và `content_revisions` tăng mãi, chưa có thời hạn giữ (cần quyết định cùng DPO, D13).
- Tải tệp về chưa có giới hạn băng thông; tấn công từ nhiều IP phải chặn ở Caddy/tường lửa.
- Khi triển khai phải bật `TRUST_PROXY`: nếu không, mọi người sau Caddy bị tính là một IP và dùng chung hạn mức (200 kết nối đang bắt tay, giới hạn đăng nhập).
- Một người tải lên từ 4 nơi cùng lúc: lượt thứ tư bị từ chối, trình duyệt có thể hiện "Không thể kết nối máy chủ" thay vì "tải quá nhanh". Chọn nhiều tệp trong một ô soạn không bị ảnh hưởng (gửi lần lượt).
- Giao diện sửa câu hỏi/câu trả lời/bài diễn đàn; gợi ý @tên ngoài chat; ảnh thu nhỏ; xem dung lượng đã dùng.

**Chưa làm theo kế hoạch:** T7 (Ask an Expert, Knowledge Hub), chờ D12.

## Tự dừng khóa tài khoản khi LMS trả sai (hoàn thành, chờ duyệt)
ADR-023, migration 0012, `services::community::sync_stale`.
- **Quy tắc:** không khóa ai trong lượt nếu số người bị LMS báo "không tìm thấy" **hoặc "bị khóa"** vượt 10% của lượt, hoặc cộng dồn 24 giờ vượt 10% toàn bộ tài khoản. Tới 5 người thì luôn khóa bình thường.
- **Khi dừng:** phiên giữ nguyên, người khác vẫn được đồng bộ, ghi log mức ERROR mỗi lượt. LMS đúng lại thì tự hồi phục, không cần thao tác.
- **Nếu số liệu đúng** (ví dụ hết hợp đồng một doanh nghiệp): đặt `LMS_SYNC_MAX_LOCK_PERCENT` (1–100, 100 = tắt), khởi động lại; xong thì trả về 10.
- **Sửa kèm:** người chưa xử lý được không còn đứng đầu hàng chặn người khác; một người lỗi dữ liệu không còn dừng cả lượt; người vừa đăng nhập lại không bị câu trả lời cũ của LMS khóa.

**Kiểm chứng** (PG 16.15 cục bộ): Rust 176 pass/0 fail/2 ignored (thêm 6) · e2e thật 30/30 · 5/5 đột biến bị test bắt · clippy, fmt, `cargo audit`, `cargo deny` sạch.

**Hạn chế**
- Trong lúc dừng, người thật sự bị thu hồi quyền vẫn dùng được phiên đang mở. Đăng nhập mới vẫn hỏi LMS.
- Không phát hiện LMS trả thiếu **ghi danh** hàng loạt: người dùng bị chuyển sang chỉ đọc, tự trở lại ở lượt sau khi LMS đúng.
- Cảnh báo mới dừng ở log, chưa gửi tới ai.

## Quét virus PDF (D11)
ADR-024, migration 0013, crate `community-scan`, `VIRUS_SCAN_PLAN.md` §8.

**Lỗi có từ trước, tìm thấy khi làm phần này:** ô soạn tin chat bị dựng lại một lần trong lúc trang tải (hai phần tử anh em trùng `key`), nên chữ hoặc ảnh vừa nhập có thể mất. Khi ép CPU bận, test dán ảnh hỏng 15/45 lần; sau khi sửa 0/45. e2e có thêm kiểm tra ô soạn không bị thay.
