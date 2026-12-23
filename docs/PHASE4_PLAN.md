# PHASE 4 PLAN — Chat nhóm realtime, Upload, hoàn thiện tồn đọng (GATE: chờ duyệt)

Phiên bản 0.1-draft · **Proposed.** Phase 3 đã đóng (`PHASE3_PROGRESS.md`). Chưa viết mã Phase 4. Không ước lượng thời gian (chưa có dữ liệu năng suất ổn định; sẽ báo số thực sau lát cắt đầu). Ràng buộc bảo mật của các phase trước **giữ nguyên**: không SSH/DB/LMS production, không đụng DNS/Caddy, không deploy lên VPS hiện tại, chỉ dữ liệu giả, không sao chép mã GPL/AGPL, không thêm Redis/Kafka/K8s/microservice khi chưa có số liệu chứng minh cần.

## 1. Mục tiêu và phạm vi
**Theo `DEVELOPMENT_ROADMAP` P4:** chat realtime + upload, "test tải hub, đo RAM".
**Trong phạm vi:** FS-CH-01 (channel + topic + unread cursor), FS-CH-02 (WebSocket: ticket, resume, backpressure, shutdown), upload tệp (đặc tả mới, §5), UI chat (wireframe §7), nợ Phase 3 ưu tiên cao (§3).
**Đề xuất đưa vào nhưng cần bạn chốt (D12):** Ask an Expert (FS-EX-01) và Knowledge Hub (FS-KH-01) — spec đã có, chưa làm ở Phase 3, nhỏ so với chat.
**Ngoài phạm vi:** triển khai VPS/Caddy (P6), staging + pentest (P5), LMS thật, email digest, DM riêng tư, nested reply, typing indicator, badges, MCP/AI, tìm kiếm trong chat (chỉ ghi nhận), gọi video/thoại.

## 2. Quyết định cần bạn chốt TRƯỚC khi bắt đầu
| # | Vấn đề | Đề xuất mặc định | Nếu không trả lời |
|---|---|---|---|
| D5 | Repo git cho `community/` (còn từ Phase 3) | Một repo chứa `community/` (+ `docs/`) để CI chạy PG 17 ngay ở lát T0 | CI vẫn không chạy; **không** thể hứa "xanh trong CI" cho Phase 4 |
| D8 | Ai tạo channel; phạm vi | Channel thuộc 1 community; admin community tạo; mặc định mỗi community có `#chung`; mọi thành viên ghi được tham gia tự động; **không DM, không channel liên-community** | Áp dụng đề xuất |
| D9 | Presence ("● 12 online") | **Defer** (không làm ở Phase 4): tốn kết nối/CPU, cần đo trước | Defer |
| D10 | Upload: loại tệp, cỡ, nơi lưu | Chỉ ảnh (PNG/JPEG/WebP/GIF) + PDF; ≤ 5 MB/tệp, quota 200 MB/user; lưu **đĩa cục bộ ngoài web root**, không S3; ảnh được **mã hóa lại** (bỏ EXIF/GPS) | Áp dụng đề xuất (loại khác = Defer) |
| D11 | **Quét virus cho PDF/tệp** (SECURITY §4 còn mở) | Phase 4 **không** quét (không có ClamAV); PDF phục vụ `Content-Disposition: attachment` + `nosniff`, kèm cảnh báo ở UI; quét virus là điều kiện trước go-live | Áp dụng đề xuất, ghi là rủi ro mở |
| D12 | Ask an Expert + Knowledge Hub có vào Phase 4? | Có, như lát cắt T6 **sau** điểm dừng upload; cần xác nhận D2 (chuyên gia gán trong community) | Không làm, chuyển Phase 5 |
| D13 | Lưu giữ tin nhắn chat & quyền riêng tư | Giữ vĩnh viễn như Q&A; tác giả ẩn danh hóa khi xóa tài khoản (D4); **cần DPO xác nhận** | Áp dụng đề xuất; cờ pháp lý trước go-live |
| D14 | Chat tin nhắn: sửa/xóa | Tác giả sửa trong 15 phút, xóa mềm; staff gỡ có lý do → đi qua `moderation::apply` + modlog như S7 | Áp dụng đề xuất |
| D15 | Mở rộng ngang | Giữ ADR-004: **1 instance**, hub trong tiến trình; khởi động lại ⇒ client `resync_required` | Áp dụng đề xuất |
| D16 | Các quy tắc S2/S3/S6/S7 đã "Duyệt" chung chung | Xác nhận lại từng cái hoặc giữ nguyên | Giữ nguyên, vẫn gắn cờ chưa xác nhận |

## 3. Nợ Phase 3 xử lý ở lát T0 (chọn lọc, theo rủi ro)
Bắt buộc (chặn chất lượng Phase 4): (a) **CI chạy thật** nếu D5 được trả lời; (b) **e2e web + API + PG thật** (hiện chỉ mock) — cần cho chat; (c) giới hạn tần suất cho **mọi** thao tác ghi (sửa/xóa/watch/bookmark/resolve) vì WebSocket mở thêm bề mặt lạm dụng; (d) giới hạn đồng thời/cache cho tìm kiếm nếu bạn chọn (câu hỏi 4 đã nêu ở S9; mặc định: **giới hạn đồng thời tổng**, chưa cache); (e) review-queue N+1 và index `(tag, thời gian)` — nhỏ, đã có số đo; (f) xác minh `FORCE RLS`/policy cho bảng chat đã có DDL (`chat_*` mới chỉ được test cô lập ở mức bảng).
Hoãn có chủ đích: tinh chỉnh PG, soak ≥ 1 giờ (làm ở T7), pentest (P5).

## 4. Lát cắt dọc (migration → store → service+policy → API → UI → test → tài liệu)
Mỗi lát: test PG thật, mutation test cho bất biến chính, báo số thật, liệt kê hạn chế. Điểm dừng báo cáo **in đậm**.

| Lát | Nội dung | Tiêu chí chấp nhận chính (kiểm chứng được) |
|---|---|---|
| T0 | Nợ §3 | CI xanh (nếu D5); e2e web+API+PG chạy ≥ luồng hỏi/đáp, forum, kiểm duyệt; mọi route ghi có giới hạn (test duyệt từ `openapi.json`, như `security_s9`) |
| T1 | **Chat REST (chưa realtime):** channel, topic (bảng có id), message, gửi idempotent, sửa/xóa, unread cursor, mute, quyền theo membership, mention (dùng cú pháp S6) | Unread = số tin `id > cursor` (**test thuộc tính**); mute không cộng badge tổng; mất membership ⇒ mất quyền ngay; đua 2 tin ⇒ id đơn điệu, không mất; cô lập community qua HTTP + RLS |
| T2 | **Hub WebSocket:** `POST /api/ws/ticket` (1 lần, TTL ngắn, kiểm Origin), `hello/subscribe/send/ack/ping`, event từ outbox sau commit, ring buffer theo user, `resync_required`, hàng đợi gửi có biên, `CancellationToken`+`TaskTracker` | Mất mạng 30 s rồi nối lại ⇒ **không mất, không trùng**; vượt buffer ⇒ `resync_required`; client chậm bị ngắt và RAM không tăng vô hạn; user bị gỡ quyền kênh **ngừng nhận event** (kiểm lại quyền khi phát); shutdown không treo; ticket dùng lại/hết hạn/Origin sai bị từ chối |
| T3 | **Tải hub + RAM** (điểm dừng): bộ sinh tải WS, N kết nối đồng thời, tin/giây, độ trễ phát, RAM/kết nối | Báo số thật (kết nối tối đa chịu được, p95 độ trễ phát, RSS), **không** hứa trước con số; ngưỡng đặt sau đo, ghi vào ADR |
| T4 | UI chat theo wireframe §7: danh sách channel/topic, hội thoại, composer, dải unread, dải "Đang kết nối lại…", mobile 3 màn | axe sạch (sáng/tối, desktop/mobile); live region không ồn (tin mới thông báo có kiểm soát); bàn phím đầy đủ; tiếng Việt; reflow 320 px; e2e với WS thật |
| T5 | Reaction (emoji cố định, không tải ngoài) + thông báo mention trong chat (tái dùng outbox S6) | Reaction idempotent theo (user, message, emoji); mention chỉ báo người còn quyền kênh |
| T6 | **Upload** (điểm dừng): bảng `attachments`, lưu đĩa ngoài web root, sniff nội dung (không tin đuôi/`Content-Type`), mã hóa lại ảnh, quota, phục vụ qua API có kiểm quyền, gắn vào câu hỏi/trả lời/post/chat | Mọi tệp giả mạo (đuôi sai, polyglot, SVG, ảnh quá lớn/decompression bomb, đường dẫn `../`) bị từ chối; EXIF/GPS bị bỏ (test); phục vụ có `nosniff` + `Content-Disposition`; tải về chỉ khi còn quyền xem nội dung gốc; quota đúng khi đồng thời; xóa nội dung ⇒ tệp mồ côi được dọn |
| T7 | (nếu D12) Ask an Expert + Knowledge Hub | Chuyên gia chỉ thấy câu hỏi community mình; Knowledge Hub chỉ liệt kê nội dung người xem có quyền (test chéo community) |
| T8 | **Hardening Phase 4:** soak ≥ 1 giờ có chat + Q&A (rò rỉ RAM/kết nối), benchmark lại, rà soát bảo mật mở rộng (WS, upload), tài liệu, tồn đọng | Báo cáo số đo + danh sách tồn đọng trung thực; SECURITY.md cập nhật bằng bằng chứng |

Thứ tự: T0 → T1 → T2 → T3 → T4 → T5 → T6 → (T7) → T8. T4 có thể chạy song song với T3 sau khi T2 ổn định.

## 5. Thiết kế đề xuất (cần xác minh bằng mã/đo, chưa phải sự thật)
- **Hub:** `tokio::sync::broadcast` theo channel + `mpsc` có biên theo kết nối; event id = `outbox.id` (ADR-004); ring buffer theo user (kích thước chọn sau đo). Đăng ký kênh **trước**, đọc snapshot REST **sau**, áp lại event đến giữa chừng.
- **Quyền khi phát:** mỗi event kiểm lại membership (cache ngắn có hạn); sự kiện thu hồi quyền ngắt đăng ký tức thì. RLS vẫn là lớp 2 cho truy vấn REST.
- **Upload:** thư mục dữ liệu riêng (không dưới web root, `ReadWritePaths` hẹp trong systemd — chỉ ghi vào tài liệu, không chạm VPS), tên tệp là UUID, băm nội dung (SHA-256) để chống trùng; crate sniff/xử lý ảnh **chỉ chọn sau khi rà giấy phép + `cargo deny` + `cargo audit`** (ghi vào `LICENSE_DEPENDENCY_REVIEW`).
- **Chat và moderation:** tin chat là một `Kind` mới trong `moderation::apply` (cùng modlog/outbox/pre-mod hook); `review_items.target_kind` đã có `chat_message`.
- **Chặn lạm dụng:** giới hạn tin/giây/user, kích thước tin, số kết nối/user, số channel đăng ký; mọi giá trị là **khởi điểm**, hiệu chỉnh ở T3.

## 6. Chiến lược kiểm thử
- Domain: thuộc tính cho unread/cursor, ring buffer, quota.
- Store/API: PG thật; mỗi lát có test cô lập community và test mutation cho bất biến (như S7/S9).
- **WebSocket:** test tích hợp với client thật trong test (`tokio-tungstenite` hoặc tương đương — rà giấy phép), kịch bản: nối lại, mất gói, client chậm, thu hồi quyền, shutdown.
- Frontend: vitest, Playwright + axe, **e2e với API thật** (T0).
- Không dùng dữ liệu học viên thật; seed giả mở rộng `bench/seed_s9.sql` (thêm channel/tin nhắn/tệp giả).
- Test bị bỏ qua vì thiếu môi trường không được làm CI "xanh giả" (đã cấu hình ở Phase 3).

## 7. Rủi ro
| Rủi ro | Giảm thiểu |
|---|---|
| Hub trong tiến trình: 1 lỗi/restart ngắt mọi kết nối | `resync_required` + client tự nối lại; đo ở T3; không hứa HA |
| RAM VPS chưa biết; mỗi kết nối WS tốn bộ nhớ | Đo RSS/kết nối ở T3; ngưỡng kết nối/user và tổng, từ chối bằng 503 (ADR-017) |
| WebSocket qua Caddy | **Không đụng Caddy**; ghi yêu cầu cấu hình cho P5/P6; kiểm bằng proxy thử cục bộ nếu cần |
| Upload là bề mặt tấn công lớn nhất | Allow-list nghiêm, mã hóa lại ảnh, không phục vụ HTML/SVG, `nosniff`, quota; **chưa quét virus (D11)** nên PDF là rủi ro dư |
| Phụ thuộc mới (xử lý ảnh/sniff/WS) | Rà giấy phép + deny/audit trước khi thêm; không sao chép mã GPL/AGPL (Lemmy, Zulip tham khảo ở mức ý tưởng) |
| Chat sinh khối lượng ghi lớn, ảnh hưởng tìm kiếm/outbox | Đo ở T3/T8; outbox đã ≈ 450 sự kiện/s; chat không vào FTS ở Phase 4 |
| Quyền riêng tư tin nhắn (D13) | Cờ DPO trước go-live; không thu thập dữ liệu ngoài cần thiết |
| CI chưa từng chạy | D5; nếu không có, mọi kết quả chỉ là cục bộ và báo rõ |
| UI chat khó truy cập (live region, focus) | Axe + kiểm tra bàn phím ở T4; thừa nhận axe chỉ bắt một phần, cần thử trình đọc màn hình thủ công (chưa có người thử) |

## 8. Định nghĩa hoàn thành Phase 4
Mọi AC T0–T8 đạt có bằng chứng; `cargo test`/vitest/Playwright/e2e xanh (CI PG 17 nếu D5, nếu không nói rõ là cục bộ PG 16); `cargo deny/audit`, `npm audit` sạch hoặc có ngoại lệ ghi lý do; số đo hub và upload trong benchmark; SECURITY/DATABASE_DESIGN/OpenAPI cập nhật; tồn đọng trung thực. **Không** gồm triển khai production hay staging.

## 9. Điểm dừng báo cáo (không tự đi tiếp)
Sau T1 (chat REST), sau T3 (số đo hub), sau T6 (upload), sau T8. Mỗi lần: kết quả test thật, số đo, hạn chế, quyết định cần bạn. Tôi sẽ không bắt đầu T0 trước khi bạn duyệt kế hoạch này.
