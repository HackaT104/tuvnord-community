# SECURITY — Threat model & biện pháp (Gate 4, Proposed)

Mọi mục dưới đây là **thiết kế đề xuất**; chưa có mã nên chưa có kiểm thử thâm nhập. Cô lập RLS đã được kiểm chứng (DATABASE_DESIGN §7).

## 1. Tài sản & ranh giới tin cậy
Tài sản: danh tính học viên (liên kết LMS), nội dung và riêng tư theo community, session, mật khẩu role đọc LMS, backup. Ranh giới: Internet↔Caddy; Caddy↔API (loopback); API↔DB; API↔database LMS (role chỉ đọc). Nội dung người dùng là **không tin cậy**; dữ liệu từ LMS tin cậy ở mức hợp đồng nhưng được xác thực.

## 2. Mối đe dọa chính (STRIDE rút gọn) và biện pháp
| Mối đe dọa | Biện pháp |
|---|---|
| Login CSRF / token injection trong SSO | SP-initiated: `state` ngẫu nhiên lưu cookie `__Host-` + ràng buộc PKCE-style; code dùng một lần, TTL 60 s, LMS chỉ lưu SHA-256 của mã |
| Dùng lại mã đăng nhập | bảng `sso_used_codes`, chèn nguyên tử: hai yêu cầu cùng lúc chỉ một cái được (`sso_flow.rs`) |
| Đánh cắp session | cookie `__Host-` Secure HttpOnly SameSite=Lax; session id ngẫu nhiên 256 bit, DB chỉ lưu SHA-256; idle + absolute timeout; thu hồi khi LMS báo user inactive |
| CSRF | SameSite + kiểm `Origin`/`Host` cho phương thức thay đổi + header tùy biến; không dùng GET để ghi |
| XSS | Markdown → `pulldown-cmark` → **`ammonia` allow-list**; không cho HTML thô; CSP nghiêm (ARCHITECTURE §8); ảnh chỉ từ origin mình/data |
| Vượt quyền giữa community (IDOR) | policy thuần + RLS (đã kiểm chứng); 404 thống nhất cho "không có quyền" và "không tồn tại" |
| Ghi sai community | FK phức hợp (đã kiểm chứng) |
| WebSocket hijack | kiểm `Origin`, ticket ngắn hạn, quyền lọc lại khi replay, giới hạn kết nối/kích thước/tần suất |
| Lạm dụng/spam/DoS | rate limit PG theo user và IP (qua `X-Forwarded-For` chỉ từ Caddy), body limit, timeout, hàng đợi có biên, pre-moderation cho tài khoản mới |
| Upload độc hại (P4) | allow-list MIME bằng sniff nội dung, giới hạn kích thước/quota, lưu ngoài web root, phục vụ `Content-Disposition`/`nosniff`; PDF chỉ tải được sau khi quét virus (ADR-024) |
| SQL injection | SQLx tham số hóa; cấm nối chuỗi SQL (lint trong review) |
| Lộ bí mật | env file `0600` ngoài repo, systemd `EnvironmentFile`; không log token/cookie; secret scanning trong CI |
| Chuỗi cung ứng | LICENSE_DEPENDENCY_REVIEW §5 |
| Role DB quá quyền | kiểm role lúc khởi động (từ chối nếu superuser/BYPASSRLS) |
| Quyền riêng tư | chỉ lưu định danh tối thiểu từ LMS; xóa/ẩn danh theo yêu cầu = câu hỏi mở PRD §12 |

## 3. Hardening hệ thống (theo mẫu LMS, Phase 0 §9)
User riêng, `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, `ReadWritePaths` hẹp, cgroup limits; DB và API chỉ bind loopback; Docker log giới hạn; backup mã hóa và đã thử restore.

## 4. Chưa giải quyết / cần quyết định
Chính sách giữ log & PII; WAF/rate limit ở Caddy; pentest trước go-live; xác thực hai bên hợp đồng SSO phụ thuộc mã LMS (chưa xem).

## 5. Rà soát Phase 3 (S9) — bằng chứng, không phải cam kết
Phạm vi: mã Community trong repo, DB tạm, dữ liệu giả. **Không** phải pentest; **không** chạm LMS/VPS/DNS/Caddy; SSO chỉ với mock LMS.

| Mục (§2) | Trạng thái | Bằng chứng |
|---|---|---|
| Login CSRF/SSO, replay code/HMAC, session | **Đã kiểm thử** với mock | `sso_flow.rs`; session lưu SHA-256 (32 byte), token ≥ 256 bit, token thô không nằm trong DB (`security_s9`) |
| CSRF cho thao tác ghi | **Đã kiểm thử toàn bộ route** | `every_write_route_requires_exact_origin`: **35 route ghi × 5 Origin sai** (thiếu, khác miền, hậu tố, `null`, dấu `/`) ⇒ 403 `bad_origin` |
| Route cần phiên chạy được khi thiếu phiên | **Đã sửa + kiểm thử toàn bộ** | Trước S9: 22/62 route trả 422/400 (lộ lỗi schema) cho người chưa đăng nhập. Sau: middleware `require_session_cookie`; test duyệt **62/62** route từ `openapi.json` ⇒ 401 kể cả body/query sai |
| IDOR/vượt quyền giữa community | Policy + RLS | S2–S7; RLS nay phủ thêm **4 bảng moderation** (migration 0005): 6 mutation vào chính sách/hàm đều bị `rls_moderation` bắt |
| Danh tính người báo cáo | **Đã sửa** | Trước: chỉ service/API bảo vệ. Nay: `flags` không đọc/ghi trực tiếp được bằng role ứng dụng; chỉ staff đọc; người báo cáo ghi qua `flag_submit` (SECURITY DEFINER, reporter = người gọi, không có tham số giả mạo) |
| modlog bất biến | **Đã kiểm thử** | Role ứng dụng không UPDATE/DELETE được modlog (không có policy); không giả actor |
| XSS | Allow-list ammonia (S2/S5); frontend chỉ `dangerouslySetInnerHTML` HTML đã sanitize | Test snippet/markdown; **CSP chưa kiểm** (đặt ở Caddy — chưa làm, cấm đụng Caddy) |
| SQL injection | **Rà soát tĩnh** | Mọi `format!` trong SQL chỉ nối hằng/tên bảng từ enum nội bộ (`votes.rs`, `*_VIEW_SQL`); giá trị người dùng luôn `.bind`. Fuzz thủ công 8 đầu vào độc (`'; DROP TABLE…`, `%00`, 5.000 ký tự) ⇒ không 5xx, không lộ SQL/đường dẫn/tên bảng |
| Header phản hồi | **Đã thêm** | `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, **`Cache-Control: no-store` cho `/api/*` và `/auth/*`** (JSON riêng tư không được cache chung) — kiểm 8 loại phản hồi kể cả lỗi 401/403 |
| Lạm dụng/DoS | **Một phần** | Rate limit (tạo bài, vote/báo cáo, tìm kiếm, đăng nhập); body 1 MB; timeout 30 s; **mới: timeout kết nối/câu lệnh ⇒ 503** (xem BENCHMARK_S9). **Chưa có**: giới hạn cho sửa/xóa/watch/bookmark/resolve (không giới hạn mỗi user); giới hạn tổng tìm kiếm; giới hạn kích thước/số lượng theo tổng thể |
| Lộ bí mật | Rà soát | Không log token/cookie (grep); không có chuỗi giống khóa/mật khẩu trong mã/SQL/FE/bench; chưa có secret-scanning chạy trong CI (CI chưa chạy) |
| Chuỗi cung ứng | **Sạch tại thời điểm đo** | `cargo deny` (advisories/bans/licenses/sources) ok; `cargo audit` 270 crate không lỗ hổng; `npm audit` 0 |
| Role DB quá quyền | Có | Khởi động từ chối superuser/BYPASSRLS (trừ worker/search có cấp phép tường minh); search role SELECT-only (ADR-016) |
| WebSocket (P4 T2) | Origin khớp chính xác; vé 1 lần 30 s gắn phiên, không nằm trong URL; quyền + phiên kiểm lại ở MỖI sự kiện và khi phát lại; đăng xuất đóng ngay; trần kết nối/khung/hàng đợi; NOTIFY chỉ mang định danh | `ws_t2.rs`, 15 mutation; chưa pentest, chưa thử qua Caddy. Bổ sung T8: §6 |
| Upload (P4) | Nhận dạng bằng nội dung, mã hóa lại ảnh, trần điểm ảnh trước khi giải mã, quyền kiểm mỗi lần tải, RLS, hạn mức theo người và toàn hệ thống (T6) | `services::media` (8 test: giả đuôi, SVG, polyglot, bom giải nén, EXIF/GPS), `attachments_t6.rs` (8 test). **PDF chưa quét virus**. Đã thử tệp hỏng ở T8 (§6) |

**Hạn chế của đợt rà soát:** không có pentest/DAST; không fuzzing tự động thật sự; không kiểm lỗi logic nghiệp vụ ngoài các test đã viết; mock LMS ≠ LMS thật nên **hợp đồng SSO chưa được xác thực**; chưa kiểm hiệu lực CSP/HSTS/cookie `Secure` ở môi trường có TLS (cookie `__Host-` + `Secure` được kiểm ở mức header trong test, không qua trình duyệt thật).

## 6. Rà soát Phase 4 (T8) — WebSocket, tệp đính kèm, Markdown
Phạm vi và giới hạn như §5: tự rà mã và test trên dữ liệu giả, **không phải pentest**.

| Vấn đề tìm ra | Ai khai thác được | Sửa | Bằng chứng |
|---|---|---|---|
| Markdown lồng sâu (`* - * - …`) làm bước làm sạch HTML chậm vượt mức bình phương: 16.384 ký tự mất 0,7 giây CPU, 65.535 ký tự vượt 20 giây; vài bài cùng lúc chiếm hết nhân CPU | Mọi thành viên | Bỏ thẻ lồng quá 20 tầng, giữ chữ | `deep_nesting_is_flattened_and_stays_fast`; 24 mẫu lặp ở độ dài tối đa: chậm nhất 60 ms |
| Kết nối WebSocket chưa xuất trình vé vẫn giữ chỗ 5 giây, không giới hạn theo IP ⇒ chiếm hết 2.000 chỗ | Người chưa đăng nhập (tự đặt `Origin`) | Tối đa 200 kết nối đang bắt tay mỗi IP | `silent_connections_only_use_the_share_of_their_ip` |
| Một khung `subscribe` 200 kênh = 200 truy vấn, gửi được 10 khung/giây | Mọi thành viên | Một truy vấn cho cả khung; tính phí khung theo số kênh | `bulk_subscribe_is_charged_by_channel_count` |
| 16 lượt tải lên thật chậm của một người chặn mọi người khác tới 120 giây | Mọi thành viên | Tối đa 3 lượt cùng lúc mỗi người | `stalled_uploads_of_one_person_do_not_block_others` |
| Phiên hết hạn, khóa chống gửi trùng, bộ đếm và outbox không bao giờ được dọn (tài liệu ghi là có) | — | `store::retention`, mỗi giờ, role worker | `retention_deletes_only_expired_rows` |

**Thử đầu vào hỏng** (`cargo run --release -p services --example fuzz`, biến dị ngẫu nhiên, không dẫn đường theo độ phủ): khoảng 680.000 tệp hỏng (JPEG thường/progressive/CMYK, PNG 8/16 bit/bảng màu/trong suốt, WebP, GIF, PDF) và 2,4 triệu chuỗi Markdown: 0 panic, 0 thẻ hay liên kết ngoài danh sách cho phép.
**CSP** ở `ARCHITECTURE.md` §8 đã chạy với giao diện thật trên Chromium: toàn bộ e2e chạy dưới CSP này, 0 vi phạm (`csp.spec.ts`). Chưa kiểm trên Safari/Firefox, chưa qua Caddy.

**Quét virus PDF (ADR-024):** quét hỏng, hết giờ hoặc bị dừng thì tệp vẫn khóa; vượt giới hạn giải nén (25 MB một tệp con, 100 MB tổng) hoặc có mật khẩu thì bị chặn; PDF 30 ngày gần nhất được quét lại mỗi đêm. Không bắt được virus quá mới hay đường dẫn lừa đảo trong PDF.
**Còn mở:** triển khai và đo trình quét trên staging; tấn công từ nhiều IP phải chặn ở Caddy/tường lửa; tải tệp về chưa có giới hạn băng thông; độ trễ thu hồi quyền từ LMS (`PHASE4_PROGRESS.md` T8); pentest. LMS trả sai hàng loạt: đã có cơ chế tự dừng (ADR-023), cảnh báo mới ở mức log.

## Ảnh đại diện dùng chung (ADR-028)
| Rủi ro | Biện pháp (test ở `crates/sso/tests/avatar.rs`) |
|---|---|
| Trang khác đổi ảnh hộ | `PUT` bắt buộc `Sec-Fetch-Site: same-origin` và `application/json`; không bật CORS |
| Đổi ảnh của người khác | chỉ lấy người dùng từ `/api/v1/me`; thân có trường lạ (như `user_id`) thì 400 |
| Lộ cookie LMS | chỉ gửi tới 127.0.0.1; không ghi log ở cầu; Caddy `log_skip` |
| Cầu bị chiếm | role `community_avatar` chỉ gọi được ba hàm (đọc ảnh, đổi ảnh, đếm chưa đọc), không đọc được bảng nào |
| Dò hoạt động của người khác qua `/sso/unread` | chỉ đếm cho người của cookie; chỉ trả một con số; trang khác tên miền gọi thì 403 |
| Gọi dồn dập | 120 lần xem, 20 lần đổi mỗi người mỗi phút; tối đa 32 câu hỏi LMS cùng lúc |
