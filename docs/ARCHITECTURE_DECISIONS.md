# ARCHITECTURE DECISIONS (ADR-001…015) — Proposed, chờ Gate 4

Định dạng: Quyết định · Lý do/bằng chứng · Đã cân nhắc · Hệ quả/rủi ro. Mọi ADR trạng thái **Proposed**.

**ADR-001 Triển khai:** `community-api` systemd + Postgres Docker riêng + Caddy phục vụ static. *Lý do:* khớp mô hình LMS (Phase 0), VPS không có Rust/Node. *Thay thế:* Docker cho API (tốn RAM/phức tạp), chung DB với LMS (vi phạm cô lập). *Rủi ro:* RAM VPS 3.8 GiB chung — cần đo staging.

**ADR-002 Workspace:** 6–7 crate (domain/store/services/realtime/lms-client/api/test-support). *Lý do:* Lemmy tách lớp tương tự (Source-verified) nhưng ta giữ ít crate để build nhanh. *Thay thế:* một crate (khó tách policy thuần), >15 crate (build chậm).

**ADR-003 DB:** SQLx (truy vấn kiểm tra lúc biên dịch, `.sqlx` offline), UUIDv7 ở ứng dụng, bigint identity cho log, `text+CHECK`. *Thay thế:* Diesel (Lemmy dùng; ta ưu tiên SQL tường minh), SeaORM. *Hệ quả:* migration viết tay.

**ADR-004 Realtime:** hub trong tiến trình, event_id = outbox id, ring buffer, `resync_required`, kênh có biên. *Lý do:* 1 instance; Zulip dùng event queue tương tự (Source-verified). *Thay thế:* Redis pub/sub (chưa có bằng chứng cần). *Rủi ro:* mất trạng thái hub khi restart → client resync; scale ngang cần đổi sang LISTEN/NOTIFY hoặc broker (hoãn).

**ADR-005 Phân quyền:** policy thuần ở `domain` + RLS theo community làm lớp 2. *Bằng chứng:* RLS 5/5 ca (DATABASE_DESIGN §7). *Thay thế:* chỉ ứng dụng (một lỗi = lộ chéo community). *Rủi ro:* quên `SET LOCAL` → 0 dòng; role superuser bỏ qua RLS → kiểm lúc khởi động.

**ADR-006 SSO:** SP-initiated code flow + state + exchange HMAC. *Lý do:* chống login CSRF. Cần thay đổi LMS (xem LMS_INTEGRATION).

**ADR-007 Session:** opaque, server-side, lưu hash, cookie `__Host-`. *Thay thế:* JWT (khó thu hồi). LMS dùng server-side session (Phase 0) nên nhất quán.

**ADR-008 Tìm kiếm:** FTS `simple` + `unaccent` + `pg_trgm` trong Postgres. *Bằng chứng:* kiểm chứng tiếng Việt (DATABASE_DESIGN §7). *Thay thế:* Elasticsearch/Meilisearch (thêm dịch vụ, chưa cần). *Hạn chế:* không stemming; mơ hồ dấu.

**ADR-009 Markdown:** `pulldown-cmark` + `ammonia` allow-list; lưu nguồn Markdown + HTML đã sanitize; CSP. *Rủi ro:* MPL-2.0 qua ammonia (chấp nhận).

**ADR-010 API contract:** REST JSON + OpenAPI (`utoipa`) sinh client TS; WebSocket tách riêng. *Rủi ro:* nâng utoipa 6 chưa đánh giá.

**ADR-011 Tác vụ nền:** outbox bền + worker trong tiến trình + advisory lock. *Thay thế:* hàng đợi ngoài (chưa cần). Tránh `spawn` bắn-rồi-quên cho việc không được mất.

**ADR-012 Rate limiting:** bảng PG, theo user/IP, cửa sổ trượt. *Thay thế:* Redis (hoãn). Cần đo chi phí ghi ở tải cao.

**ADR-013 Frontend:** React+Vite+TS+Tailwind+shadcn, build tĩnh, Caddy phục vụ, cùng origin với API (tránh CORS). Chi tiết DESIGN_SYSTEM.

**ADR-014 Phát hành/rollback:** releases/ + symlink; migration expand/contract; `pg_dump` trước migrate và đã thử restore.

**ADR-015 Build/CI:** build ngoài VPS, baseline CPU (không `target-cpu=native`), `--locked`, `cargo deny/audit/auditable`, `sqlx prepare --check`, test tích hợp với Postgres thật 17.

**ADR-016 Đường truy vấn tìm kiếm bỏ RLS (đã áp dụng ở S5):** tìm kiếm và gợi ý trùng lặp chạy bằng pool riêng, role `community_search` — `NOSUPERUSER BYPASSRLS`, chỉ `SELECT` trên các bảng/cột cần thiết (không ghi, không đọc `sessions`/`outbox`/`content_revisions`/`lms_user_id`). *Lý do (có đo):* dưới RLS planner không dùng được index GIN (`@@` không leakproof), từ hiếm trên 200k câu hỏi tốn 215 ms thay vì ≈ 15 ms (BENCHMARK_S5_SEARCH). *Bù lại:* quyền tính tường minh trong service (`ELIGIBLE_SQL`: membership còn hạn, user active, không suspend) và truyền vào mọi nhánh `community_id = ANY($1)`; có test cô lập (người ngoài, suspend, hết hạn, nội dung hidden/pending/deleted), mutation test, test role không ghi được, và guard khởi động `assert_search_role_safe` (từ chối superuser/role có quyền ghi). Không đặt `SEARCH_DATABASE_URL` ⇒ tìm kiếm chạy qua RLS (đúng nhưng chậm). *Rủi ro còn lại:* một lỗi trong `ELIGIBLE_SQL`/bộ lọc sẽ lộ chéo community mà RLS không chặn thay — vì vậy mọi thay đổi SQL tìm kiếm cần chạy lại `search_s5`. *Thay thế đã cân nhắc:* hàm SECURITY DEFINER (vẫn bị FORCE RLS), materialized scope (phức tạp), chấp nhận chậm (không đạt).


## ADR-017 — Bảo vệ quá tải bằng timeout kết nối/câu lệnh và 503 (S9)
**Bối cảnh:** đo ở 64 người dùng đồng thời, tìm kiếm từ phổ biến xếp hàng ≈ 2,3 s và kéo chậm mọi endpoint; lỗi pool/timeout trả 500.
**Quyết định:** `acquire_timeout` 3 s (pool chính) / 2 s (tìm kiếm); `statement_timeout` 10 s / 3 s / 30 s (worker); `PoolTimedOut` và SQLSTATE `57014` ⇒ HTTP 503 (client thử lại). Dispatcher outbox chạy liên tục khi lô đầy.
**Đánh đổi:** quá tải làm một phần yêu cầu thất bại (≈ 3 % tìm kiếm trong hỗn hợp, 25 % khi 64 client chỉ tìm kiếm) thay vì chậm cho tất cả. Ngưỡng là giá trị khởi điểm đo trên 4 vCPU dùng chung, **chưa hiệu chỉnh trên VPS thật**. Chưa có giới hạn đồng thời theo endpoint hay cache — là phương án tiếp theo nếu số liệu thật cần.

## ADR-018 — Giới hạn ghi theo người dùng và cổng đồng thời cho tìm kiếm (Phase 4 T0)
**Quyết định:** (1) middleware `write_limit`: mọi POST/PUT/PATCH/DELETE `/api/*` (trừ logout) của một phiên hợp lệ dùng chung bucket `write:user:<id>`, 120/60 s; bucket riêng (tạo bài, vote) giữ nguyên. (2) Semaphore 8 chỗ cho tìm kiếm + gợi ý; hết chỗ ⇒ 503 ngay, **trước** bộ đếm rate limit (không trừ hạn mức người dùng).
**Bằng chứng:** A/B trong BENCHMARK_S9_API (bổ sung T0). **Đánh đổi:** thêm một lần tra phiên + một lần ghi `rate_limits` cho mỗi thao tác ghi (chưa đo A/B riêng); 120 và 8 là giá trị khởi điểm; cổng nằm trong tiến trình (đúng với 1 instance, ADR-004). Cổng không công bằng theo người dùng: một người có thể chiếm nhiều chỗ trong hạn mức 60 tìm kiếm/phút.

## ADR-019 — Chat: id theo thứ tự commit, con trỏ đã đọc, quyền theo kênh (Phase 4 T1)
**Quyết định:** (1) `chat_messages.id` (bigint) là cursor; mọi đường cấp id khóa hàng `chat_topics` trước, nên trong một topic thứ tự id = thứ tự commit. (2) Tin được duyệt nhận id mới. (3) `uid` (uuid) là định danh ổn định cho sửa/báo cáo/kiểm duyệt. (4) Chưa đọc = đếm từ con trỏ, dừng ở 100, không lưu hàng cho mỗi (user, tin). (5) RLS theo kênh qua `visible_channels()`; `channel_id` nhân bản xuống tin nhắn, FK kép bảo đảm khớp topic.
**Đánh đổi:** gửi tin trong CÙNG topic bị tuần tự hóa (chưa đo trần thông lượng, sẽ đo ở T3). Thứ tự id chỉ bảo đảm trong một topic, không bảo đảm giữa các topic ⇒ **T2 không được dùng `max(id)` toàn cục làm điểm resume.** Rủi ro tương tự với `outbox.id` (ADR-004: event_id = outbox id): phải xử lý khi thiết kế hub.

## ADR-020 — Realtime: NOTIFY từ outbox, điểm nối `epoch.seq`, kiểm quyền lúc phát (Phase 4 T2; sửa ADR-004)
**Quyết định:**
1. Nguồn sự kiện là trigger `AFTER INSERT` trên `outbox` gọi `pg_notify` (chỉ với `chat.*`). PostgreSQL chỉ phát khi commit và theo thứ tự commit. Hub KHÔNG đọc outbox theo id: id cấp trước commit nên `id > N` có thể sót. Worker thông báo không liên quan, hub vẫn chạy khi worker tắt.
2. Id sự kiện là `epoch.seq` do hub cấp, client coi là chuỗi mờ. `epoch` đổi khi khởi động lại hoặc khi có thể đã sót (mất LISTEN, ba lần không đọc được nội dung) ⇒ `resync_required`. Không bao giờ âm thầm sót.
3. Một ring buffer chung cho cả hub (chỉ định danh), không phải mỗi người dùng một cái: bộ nhớ không phụ thuộc số người. Vì vậy client không cần gửi `ack{event_id}` như FEATURE_SPEC; `ack` giờ là phản hồi của máy chủ cho `send`.
4. Quyền và phiên kiểm lại bằng MỘT truy vấn cho mỗi sự kiện (`chat_audience`), không cache. Nội dung đọc lại lúc phát, dưới danh nghĩa một người nhận (RLS vẫn là lớp hai).
**Đánh đổi:** `NOTIFY` tuần tự hóa phần commit của các transaction có thông báo trong cùng database, và dispatcher xử lý tuần tự từng sự kiện ⇒ trần thông lượng **chưa đo, T3 phải đo**. LISTEN cần kết nối trực tiếp (không qua PgBouncer transaction mode). Vé và ring nằm trong bộ nhớ: khởi động lại ⇒ client xin vé mới và tải lại.
**Mở rộng ngang:** mỗi instance tự nghe NOTIFY nên nhận đủ sự kiện, nhưng vé và ring là của riêng từng instance ⇒ vẫn cần sticky session. Chưa thử; giữ 1 instance (D15).

## ADR-021 — Ngưỡng và cách phát của hub theo số đo (Phase 4 T3)
**Quyết định:** (1) Dispatcher gom các sự kiện đã đến (≤ 128, không chờ thêm), mỗi kênh một lần kiểm quyền + một lần đọc nội dung, 4 kênh song song, **pool DB riêng 5 kết nối**. Quyền vẫn kiểm sau commit và ngay trước khi phát; thứ tự phát giữ nguyên. (2) `TCP_NODELAY`; `SO_SNDBUF` 64 KB (kernel nhân đôi) cho mọi kết nối của API. (3) Giữ trần mặc định 2.000 kết nối, đổi bằng `WS_MAX_CONNS`; giữ hàng đợi 256, vòng đệm 10.000, chat 30 tin/phút.
**Bằng chứng:** `benchmarks/BENCHMARK_T3_WS.md`: 5.000 kết nối vẫn chạy với 110 MB RSS trong môi trường thử; chưa nâng trần vì chưa biết RAM VPS và chưa soak.
**Ngưỡng cần xem lại thiết kế:** duy trì > 200 tin/giây toàn hệ thống. Khi đó tối ưu đường GỬI trước (số truy vấn và commit mỗi tin), không phải hub.
**Đánh đổi:** `SO_SNDBUF` áp cho cả phản hồi HTTP; chấp nhận được vì Caddy ở cùng máy. Tổng kết nối PG tối đa của tiến trình: 10 + 5 (tìm kiếm) + 3 (worker) + 5 = 23.
**Yêu cầu cho P5/P6:** sau Caddy, client chậm sẽ dồn dữ liệu ở bộ đệm TCP của **Caddy**; cần giới hạn RAM/`tcp_wmem` ở đó và đo lại. Chưa đụng tới Caddy hay VPS.

## ADR-022 — Giảm chi phí mỗi tin chat (Phase 4 T8)
**Bối cảnh:** ở 300 tin/giây, p95 dao động 43–873 ms qua ba lần chạy. Mỗi tin tốn khoảng 9 ms CPU PostgreSQL và 4 commit xuống đĩa.
**Quyết định:** hàm quyền dùng trong RLS viết bằng plpgsql; `rate_limits` UNLOGGED; `last_seen_at` ghi tối đa mỗi phút.
**Kết quả (cùng máy, cùng bài đo):** p95 ở 300 tin/giây 7–9 ms; 500: 11–13 ms; 800: 21–43 ms (`benchmarks/BENCHMARK_T8_SOAK.md`). Chi phí CPU PostgreSQL giảm từ 2,4–2,8 xuống 1,1 nhân ở 300 tin/giây.
**Thay cho ngưỡng ở ADR-021:** xem lại thiết kế khi duy trì > 500 tin/giây.
**Đánh đổi:** database sập thì bộ đếm giới hạn tần suất về 0.

## ADR-023 — Tự dừng khóa tài khoản khi LMS trả sai hàng loạt
**Bối cảnh:** đồng bộ khóa tài khoản và thu hồi phiên ngay khi LMS báo không tìm thấy. LMS trả sai (database chưa sẵn sàng, đổi khóa định danh) sẽ khóa dần mọi người. Bài chạy bền đầu tiên ở T8 đã gặp đúng tình huống này.
**Quyết định:** gom cả lượt rồi mới khóa; không khóa ai khi vượt 10% của lượt hoặc 10% tài khoản trong 24 giờ (tối thiểu 5 người). Không có trạng thái "đã ngắt" phải mở lại bằng tay.
**Đã cân nhắc:** chỉ xét theo lượt ⇒ LMS sai 9% vẫn khóa hết mọi người sau vài giờ, nên có thêm mức cộng dồn.
**Đánh đổi:** thu hồi hàng loạt có thật bị hoãn cho tới khi người vận hành nâng ngưỡng.

## ADR-024 — Quét virus PDF theo đợt bằng tiến trình riêng (D11)
**Quyết định:** `community-scan` là binary, unit và role DB riêng; 15 giây xem hàng chờ một lần rồi gọi `clamscan` cho tối đa 50 tệp. PDF ở trạng thái `pending` ngay từ lúc tải lên; chỉ câu trả lời "OK" rõ ràng mới mở. Không ngoại lệ cho tác giả hay quản trị.
**Khóa ở tầng DB:** role của API không có quyền UPDATE cột `scan`, và RLS không cho nó chèn một PDF đã ghi là sạch.
**Đã cân nhắc:** `clamd` thường trực (nhanh hơn nhưng giữ 1–1,9 GB, VPS 3,8 GB không đủ); quét trong `community-api` (trần 512 MB sẽ dừng việc quét).
**Đánh đổi:** người dùng chờ tới khoảng nửa phút mới tải được PDF; cần khoảng 1 GB RAM trống trong lúc quét. Tệp làm `clamscan` sập được quét riêng với thời gian chờ tăng dần, nên không chặn tệp khác.

## ADR-025 — Đọc dữ liệu LMS qua view, nội dung ở database riêng (thay phần S2S của ADR-006)
**Bối cảnh:** chủ dự án muốn Community dùng chung dữ liệu với LMS, và chọn phương án chỉ đọc.
**Quyết định:** LMS xuất hai view và một bảng mã đăng nhập trong schema `community_export`; Community đọc bằng role `community_reader`. Đăng nhập vẫn theo luồng `state` + PKCE. Mã chỉ dùng một lần nhờ bảng `sso_used_codes` ở phía Community, vì Community không ghi được vào LMS.
**Đã cân nhắc:** gộp vào database LMS ⇒ migration, sao lưu và sự cố của hai bên dính vào nhau. API HTTP có chữ ký HMAC (đã viết rồi bỏ) ⇒ LMS phải viết và bảo trì thêm hai API cùng khóa bí mật. Đọc thẳng bảng gốc ⇒ LMS không sửa được bảng mà không làm hỏng Community.
**Đánh đổi:** Community phụ thuộc vào database LMS lúc đăng nhập và đồng bộ; lộ mật khẩu role đọc thì lộ tên, vai trò và ghi danh của mọi người dùng (không có email hay mật khẩu). Sai verifier không còn làm mã bị hủy, nhưng mã sống 60 giây và vẫn cần verifier nằm trong cookie của đúng trình duyệt.

## ADR-026 — Community chạy chung VPS với LMS, không dựng máy staging riêng
**Quyết định (chủ dự án, 2026-12-24):** Community cài trên VPS đang chạy LMS và gắn vào LMS như một phần của hệ thống. Thay đề xuất S1 của `PHASE5_STAGING_PLAN.md`.
**Giữ nguyên:** dịch vụ, database và tên miền riêng (ADR-001, ADR-025). "Tích hợp" nằm ở tài khoản, dữ liệu ghi danh và menu, không gộp mã hay database.
**Vì sao vẫn là tên miền riêng, không phải `lms…/community`:** LMS chạy nội dung SCORM của khóa học ngay trên tên miền của nó. Chung tên miền thì mã trong một gói SCORM đọc và đăng được bài bằng tài khoản người đang xem.
**Đánh đổi:** không còn nơi đo tải và diễn tập sự cố tách khỏi người dùng thật. Bù lại bằng diễn tập trên CI, mở cho nhóm nhỏ trước, có ngưỡng tự tắt (`VPS_ROLLOUT_PLAN.md`).

## ADR-027 — Dùng trang đăng nhập LMS có sẵn qua cầu đăng nhập, không sửa mã LMS
**Bối cảnh:** chủ dự án yêu cầu không thay đổi LMS; mã LMS chưa có trên GitHub.
**Quyết định:** dịch vụ `community-sso` nhận đúng đường dẫn `/sso/authorize` trên tên miền LMS (một dòng `import` trong Caddy), hỏi `/api/v1/me` của LMS bằng cookie phiên của người dùng, rồi ghi mã dùng một lần. Thay phần "LMS viết trang `/sso/authorize`" của ADR-025; phần còn lại giữ nguyên.
**Bảo mật:** chỉ hỏi LMS ở 127.0.0.1; không giữ hay ghi log cookie; role `community_sso` chỉ thêm và xóa được mã; từ chối fetch và iframe từ nội dung SCORM; mặc định `off`, mở theo danh sách.
**Đã cân nhắc:** cookie chung cho `.tuvnordvn.com` ⇒ phải sửa LMS và mở rộng chỗ SCORM với tới được. Đọc thẳng bảng phiên của LMS ⇒ phải chép lại luật hết hạn và khóa. Community tự nhận mật khẩu LMS ⇒ thêm một nơi có thể lộ mật khẩu.
**Đánh đổi:** phụ thuộc dạng JSON của `/api/v1/me`; LMS đổi thì đăng nhập mới bị từ chối (không cho nhầm người). Chưa có phiên LMS thì chuyển thẳng sang trang đăng nhập LMS; trang đó đưa người dùng quay lại khi `LMS_LOGIN_URL` có `?from=community`.

## ADR-028 — Ảnh đại diện dùng chung: Community lưu, LMS đọc và đổi qua `community-sso`
**Bối cảnh:** chủ dự án muốn đổi ảnh ở bên nào thì bên kia cũng thấy; không ghi database LMS, không sửa `lms-api`; phần lớn tài khoản LMS chưa từng vào Community.
**Quyết định:** thêm `GET`/`PUT /sso/avatar` và `GET /sso/avatars/1.webp`…`24.webp` vào `community-sso`. Người có tài khoản: `users.avatar` như cũ. Người chưa có: bảng tạm `lms_avatars` theo id LMS; trigger trên `users` chuyển sang lúc tài khoản được tạo rồi xóa dòng tạm. Ảnh nhúng trong chương trình từ đúng các tệp của giao diện.
**Quyền:** role mới `community_avatar` chỉ gọi được hai hàm `lms_avatar_get` và `lms_avatar_set`, không đọc hay ghi thẳng bảng nào. Thiếu cấu hình thì ảnh trả 503, đăng nhập không bị ảnh hưởng.
**Vì sao dùng trigger:** sau khi quay lui, mã cũ vẫn tạo tài khoản; trigger giúp ảnh chọn ở LMS không bị bỏ sót. Khóa theo người để đổi ảnh đúng lúc tài khoản đang được tạo không làm mất ảnh.
**Đã cân nhắc:** tạo sẵn tài khoản Community khi đổi ảnh ⇒ thiếu tên và vai trò, sai số thành viên. `community-api` tự hỏi LMS ⇒ API phải nhận cookie LMS và biết `SSO_MODE`. Cầu gọi API bằng khóa nội bộ ⇒ thêm một bí mật và một đường vào không qua phiên.
**Đánh đổi:** nội dung SCORM chạy cùng tên miền LMS nên có thể đổi ảnh của người đang xem (chỉ trong 24 ảnh, 20 lần/phút). Trình duyệt không gửi `Sec-Fetch-Site` (Safari trước 16.4) xem được ảnh nhưng không đổi được từ LMS.

## ADR-029 — Quản trị viên LMS là quản trị viên của mọi cộng đồng
**Bối cảnh:** chủ dự án yêu cầu quản trị viên quản trị được Community. Trước đó `super_admin` được policy cho quyền nhưng RLS, tìm kiếm và danh sách cộng đồng chỉ nhìn `memberships`, nên thực tế không làm được gì ở khóa không ghi danh; `lms_admin` không có quyền gì thêm.
**Quyết định:** `super_admin` và `lms_admin` có dòng `memberships` thật (`role = admin`, `source = lms_admin`) ở mọi cộng đồng, do trigger trên `users` và `communities` cấp (migration 0018). Mất vai trò ở LMS thì mất quyền trong lần đồng bộ kế tiếp (tối đa khoảng 15 phút), chỉ còn quyền theo ghi danh.
**Phạm vi quyền:** đọc, kiểm duyệt, chat và quản lý chuyên mục ở mọi khóa và tổ chức, kể cả kênh riêng. Mọi hành động quản trị vào nhật ký kiểm duyệt.
**Đã cân nhắc:** thêm nhánh "là quản trị viên" vào từng hàm RLS và câu truy vấn ⇒ nhiều chỗ, sót một chỗ là lỗi như cũ hoặc lộ dữ liệu.
**Đánh đổi:** quản trị viên thấy mọi cộng đồng trong danh sách của mình và nhận thông báo báo cáo vi phạm ở mọi nơi. Không tính vào số thành viên của khóa. Quyền gán tay cho người đó ở cộng đồng bị thay, không khôi phục khi họ thôi làm quản trị.

## ADR-030 — Ảnh bìa khóa học: Community chép từ LMS và tự phục vụ
**Bối cảnh:** thẻ cộng đồng chọn ảnh theo từ khóa trong tên nên nhiều khóa trùng ảnh. LMS có ảnh bìa thật, công khai; CSP `img-src 'self' data:` không cho tải thẳng từ tên miền LMS; không sửa LMS, Caddy hay CSP.
**Quyết định:** `community-api` đọc `GET /api/v1/pages/courses` của LMS lúc khởi động và 5 phút một lần (LMS lỗi thì thử lại sau 30 giây), chép ảnh vào bảng `course_covers`, ghép theo `communities.lms_ref`. Phục vụ ở `/api/covers/<sha256>`, cần đăng nhập; ảnh đổi thì địa chỉ đổi nên trình duyệt được giữ lâu dài. API trả `cover_url`, hoặc `null` để giao diện dùng ảnh minh họa.
**Giữ hay bỏ ảnh:** chỉ bỏ khi khóa còn trong danh sách và LMS nói rõ `thumbnail_path` là `null` hoặc rỗng. LMS lỗi, danh sách lạ, khóa ngừng phát hành, ảnh hỏng: giữ ảnh đang có.
**An toàn:** chỉ gọi `http://127.0.0.1:<cổng>` (`LMS_HTTP_URL`), không theo chuyển hướng, không gửi header nào ngoài `Host`; đường dẫn ảnh đúng dạng `<uuid>/<uuid>.(webp|jpg|jpeg|png)`; tối đa 4 MB; xác định loại bằng nội dung và giải mã thử trước khi lưu.
**Đã cân nhắc:** lưu tệp trên đĩa ⇒ thêm một nơi phải sao lưu và dọn; trong database thì sao lưu, khôi phục có sẵn. So `thumbnail_path` để khỏi tải lại ⇒ bỏ sót ảnh bị thay tại chỗ; tải lại trong cùng máy rất rẻ.
**Đánh đổi:** đổi ảnh ở LMS thì Community trễ tối đa 5 phút, và trang đang mở phải tải lại. Bản sao lưu lớn thêm vài trăm KB mỗi khóa.

## ADR-031 — Số chưa đọc của Community hiện trên LMS
**Bối cảnh:** LMS muốn hiện số thông báo và tin nhắn chưa đọc cạnh mục "Cộng đồng", cho cả người chưa mở Community trong trình duyệt đó.
**Quyết định:** thêm `GET /sso/unread` vào `community-sso`, theo cách của `/sso/avatar` (ADR-028): nhận diện bằng cookie `lms_session` qua `/api/v1/me`, không nhận id người dùng, chỉ trả `{"unread": n}`. Database chỉ cho role `community_avatar` gọi thêm một hàm `lms_unread` (migration 0020). Không tạo phiên Community, không ghi gì.
**Một nguồn số liệu:** `lms_unread` và `GET /api/unread` (chuông, phong thư và dấu "tin mới" của từng cộng đồng) cùng dùng hàm `unread_by_community`; test so với hai số đếm cũ (`/api/notifications/unread-count`, `/api/chat/unread-count`), hai địa chỉ này giữ lại cho trang đang mở từ bản trước.
**Lỗi:** luôn JSON, không chuyển hướng; toàn bộ yêu cầu quá 1 giây thì `503`, để trang LMS không phải chờ.
**Đánh đổi:** một tin nhắc tên trong phòng trò chuyện được tính hai lần (một thông báo, một tin nhắn), đúng như hai nút trên thanh của Community. Tin nhắn đếm tối đa 100 mỗi cộng đồng.
