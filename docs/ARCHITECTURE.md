# ARCHITECTURE — TÜV NORD Learning Community (Rust backend)

Phiên bản: 0.1-draft · Gate 4 · **Proposed, chờ phê duyệt**. Quyết định chi tiết và lựa chọn thay thế: `docs/ARCHITECTURE_DECISIONS.md` (ADR-001..015).
Nhãn: **Verified (thực nghiệm)** = tôi đã chạy; **Source-verified** = từ báo cáo nghiên cứu; còn lại **Proposed**.

## 1. Bối cảnh và ràng buộc

| Ràng buộc | Giá trị | Nguồn |
|---|---|---|
| VPS | 4 vCPU Broadwell 2.0 GHz (QEMU), 3.8 GiB RAM, 2 GiB swap, Ubuntu 24.04 | Phase 0 §2 (Observed) |
| Đang chạy | Caddy v2, `lms-api` (systemd), `lms-db` (Docker, Postgres 17) | Phase 0 §3 |
| VPS **không** có Rust/gcc/Node | build ngoài VPS | Phase 0 §11 |
| Không Redis/Kafka/K8s/microservices nếu chưa có bằng chứng cần | prompt Phase 1 | — |
| Cô lập: mã nguồn + DB riêng, SSO chung | prompt Phase 1 | — |

## 2. Sơ đồ hệ thống

```mermaid
flowchart TB
  B[Browser] -->|443| CD[Caddy<br/>TLS + vhost + security headers]
  CD -->|/ static + SPA fallback| WEB[(community-web dist<br/>React + Vite)]
  CD -->|/api/*, /ws| API[community-api<br/>Rust · Axum · Tokio<br/>systemd, 127.0.0.1:8090]
  API -->|SQLx pool 10| DB[(community-db<br/>PostgreSQL 17, Docker<br/>127.0.0.1:5433)]
  API --> FS[(/var/lib/community/uploads)]
  API -->|HMAC S2S, loopback| LMS[lms-api 127.0.0.1:8080<br/>exchange / introspect]
  subgraph inproc[Trong tiến trình community-api]
    HUB[WebSocket hub<br/>bounded channels]
    WK[Workers: outbox · notify · sync · cleanup]
  end
  API --- HUB
  API --- WK
  WK --> DB
```

Không có thành phần nào ngoài: **Caddy (có sẵn), 1 binary Rust, 1 PostgreSQL riêng**. Realtime chạy trong tiến trình (ADR-004), không Redis.

## 3. Cấu trúc workspace (Proposed, ADR-002)

```
community/                      (repo sản phẩm, tách khỏi research/)
├─ Cargo.toml (workspace)  rust-toolchain.toml  deny.toml  .sqlx/ (offline metadata)
├─ crates/
│  ├─ domain/      kiểu, ID, lỗi miền, **policy thuần (không IO)**, quy tắc nghiệp vụ
│  ├─ store/       SQLx: repository theo module, transaction helper, migrations
│  ├─ services/    use case: qa, forum, moderation, notify, search, identity-sync, outbox
│  ├─ realtime/    WebSocket hub, ring buffer, giao thức
│  ├─ lms-client/  client S2S (HMAC) tới LMS + bản mock cho test
│  ├─ api/         (bin) Axum router, extractor, middleware, OpenAPI, wiring, workers
│  └─ test-support/ fixture, DB test harness, bộ test cô lập community
├─ web/            React + Vite + TS + Tailwind (build tĩnh)
└─ deploy/         systemd unit, Caddy snippet, scripts phát hành/rollback
```
Hướng phụ thuộc: `api → services → store → domain`, `realtime → domain`; **domain không phụ thuộc gì ngoài `std`/serde**. Lemmy cũng tách nhiều crate theo lớp (Source-verified, báo cáo Lemmy §2); ta rút gọn còn 6–7 crate để giữ thời gian biên dịch.

## 4. Vòng đời một request

```mermaid
sequenceDiagram
  participant C as Client
  participant M as Middleware (tower)
  participant H as Handler
  participant S as Service
  participant D as PostgreSQL
  C->>M: HTTP (cookie __Host-community_session)
  M->>M: request_id · body limit · timeout · rate limit (user/IP)
  M->>M: Origin/CSRF check (POST/PATCH/DELETE)
  M->>D: tra phiên (hash id) → user, status
  M->>H: Principal{user_id, role, memberships}
  H->>S: use case(principal, input)
  S->>D: BEGIN; SET LOCAL app.user_id; policy + truy vấn có scope
  S->>D: ghi dữ liệu + outbox (cùng transaction); COMMIT
  S-->>H: kết quả
  H-->>C: JSON (HTML đã sanitize) hoặc lỗi chuẩn hóa
```
- **Mọi** truy cập DB của request người dùng đi trong transaction có `SET LOCAL app.user_id` → RLS là lớp phòng thủ thứ hai (ADR-005, **Verified**: `docs/DATABASE_DESIGN.md` §7).
- Lỗi: enum `AppError` (thiserror) ánh xạ HTTP; "không có quyền" và "không tồn tại" trả **cùng 404** (mẫu Zulip, Source-verified). Lemmy ánh xạ lỗi thô (401/404/else 400) — ta không bắt chước.
- Envelope lỗi `{code, message, request_id}`; không lộ chi tiết nội bộ.

## 5. Module nghiệp vụ

| Module | Trách nhiệm | Giai đoạn |
|---|---|---|
| identity | SSO exchange, session, đồng bộ membership từ LMS | P2 |
| policy | `can(actor, action, object)` + sinh scope SQL | P2 |
| community | communities, memberships, categories, tags, cài đặt | P3 |
| qa | câu hỏi, trả lời, vote, accept, comment, revision, duplicate | P3 |
| forum | category/topic/post, like, bookmark, trạng thái | P3 |
| search | FTS `simple`+`unaccent`, trigram, parser cú pháp | P3 |
| moderation | flag, review queue, pre-mod, sanction, modlog | P3 |
| notify | outbox → thông báo in-app, collapse, mức theo dõi | P3 |
| uploads | tệp đính kèm (MIME/size/quota, ngoài web root) | P4 |
| chat | channel/topic/message, unread cursor, reactions | P4 |
| realtime | WebSocket hub, resume, giới hạn | P4 |

## 6. Realtime (P4) — thiết kế

```mermaid
flowchart LR
  TX[Service: ghi DB + outbox<br/>cùng transaction] --> OB[(outbox)]
  OB --> DP[Dispatcher worker<br/>advisory lock]
  DP -->|sau commit| HUB[Hub]
  HUB --> RB[Ring buffer<br/>N sự kiện gần nhất]
  HUB --> U1[mpsc có biên → WS user 1]
  HUB --> U2[mpsc có biên → WS user 2]
```
> **Đã triển khai ở Phase 4 T2 và khác thiết kế ban đầu ở vài điểm: xem ADR-020 và `REALTIME_PROTOCOL.md` (nguồn đúng).** Sơ đồ trên: hub nghe `NOTIFY` trực tiếp, không qua dispatcher worker.
- ~~event_id = id của dòng outbox~~ → `epoch.seq` do hub cấp (ADR-020): `outbox.id` không theo thứ tự commit.
- Mỗi kết nối: `mpsc::channel(256)` **có biên**; đầy ⇒ ngắt kết nối (client chậm không làm phình bộ nhớ). Giá trị 256 là khởi điểm, chưa benchmark.
- Resume: `hello{ticket,last_event_id}`; còn trong ring buffer ⇒ replay (**lọc lại quyền lúc replay**, vì người dùng có thể đã mất quyền); không còn ⇒ `resync_required`.
- Đăng ký kênh **trước**, đọc snapshot **sau** (Zulip `/register`, Source-verified).
- Giới hạn: ≤5 kết nối/user, message ≤8000 ký tự, tần suất gửi theo token bucket, ping 25 s. **Tất cả là giá trị khởi điểm.**
- Tắt máy: `CancellationToken` + `TaskTracker` do hub sở hữu, vì axum không theo dõi WebSocket đã nâng cấp (**đã kiểm trong mã axum 0.8.9**: `on_upgrade` dùng `tokio::spawn` không theo dõi).
- Ngân sách bộ nhớ ước tính (**chưa đo**): 1.000 kết nối × ~64 KB đệm ≈ 64 MB + ring buffer vài MB — nằm trong 512 MB của `community-api`.

## 7. Tác vụ nền (ADR-011)
Chạy trong cùng tiến trình bằng `tokio::spawn` + `tokio::time::interval`, mỗi tác vụ giữ **advisory lock** để an toàn khi vô tình chạy 2 bản (rủi ro Lemmy nêu: chạy trùng khi nhiều bản sao).

| Tác vụ | Chu kỳ (khởi điểm) | Việc |
|---|---|---|
| outbox dispatcher | liên tục + poll 1 s | phát event, tạo notification |
| membership/introspect sync | 5–15 phút | cập nhật role/enrollment/is_active |
| dọn phiên (7 ngày sau hết hạn), rate_limits (1 ngày), idempotency (2 ngày), outbox đã xử lý (7 ngày) | 1 giờ, role worker | `store::retention`, theo lô 5.000 (có từ T8) |
| dọn tệp đính kèm | 1 giờ, role worker | xem T6 |
| pre-mod/sanction hết hạn | không cần job: kiểm `expires_at` lúc đọc | — |
Việc không được mất (thông báo) đi qua **outbox** có `attempts`/`next_attempt_at`, không `spawn` bắn-rồi-quên (điểm yếu Lemmy `spawn_try_task`, Source-verified).

## 8. Triển khai (ADR-001, ADR-014)

| Thành phần | Cách chạy | Giới hạn (Proposed) |
|---|---|---|
| `community-api` | **systemd** (giống `lms-api`), user riêng `community` | `MemoryMax=512M`, `MALLOC_ARENA_MAX=2` (T8), `CPUQuota=150%`, `LimitNOFILE=4096`, `TasksMax` |
| `community-db` | Docker (`postgres:17-alpine`), publish `127.0.0.1:5433` | `mem_limit 768m`, `shared_buffers≈128–192MB`, `max_connections 30`, log `max-size` |
| Frontend | file tĩnh do Caddy phục vụ | — |
| Caddy | thêm site block `community.tuvnordvn.com` | không đụng site LMS |

Hardening systemd lấy theo LMS hiện có (Observed, Phase 0 §9): `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, `ReadWritePaths=/var/lib/community`.

**Ngân sách RAM (tính từ số đo Phase 0, chưa benchmark Community):** tổng 3.8 GiB; LMS đang dùng ~0.8 GiB; Community tối đa 0.5 + 0.77 ≈ 1.27 GiB; Caddy/Docker/OS ~0.3 GiB ⇒ còn ~1.4 GiB cho page cache và đỉnh tải. **Sát ngưỡng "≥1.5 GiB cho LMS" của Phase 0** nên phải đo trên staging; mục tiêu ≥1.000 online cần nâng RAM (Phase 0 §20).

**Build:** ngoài VPS (CI). Dùng target CPU **baseline** (không `target-cpu=native`) vì máy build khác Broadwell ảo hóa của VPS; build trên Ubuntu 24.04 để glibc khớp. Dùng `cargo auditable` để nhúng danh sách dependency (REA đọc được — đã chứng minh với axum chat, báo cáo Lemmy §12).

**Caddy (Proposed, KHÔNG áp dụng; không đụng production):**
```
community.tuvnordvn.com {
  encode zstd gzip
  header {
    Strict-Transport-Security "max-age=31536000"
    X-Content-Type-Options "nosniff"
    Referrer-Policy "strict-origin-when-cross-origin"
    Content-Security-Policy "default-src 'self'; script-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
  }
  @api path /api/* /ws
  handle @api { reverse_proxy 127.0.0.1:8090 }
  handle { root * /opt/community/current/web
           try_files {path} /index.html
           file_server }
}
```
✔ T8: CSP trên đã chạy với frontend thật trên Chromium (e2e, 0 vi phạm); chưa thử Safari/Firefox. Ghi chú cũ: CSP **chưa kiểm chứng với frontend thật**: thư viện UI (Radix/floating) có thể chèn thuộc tính `style` nội tuyến, cần `style-src-attr` tương ứng; chỉ nới phần style, không nới script. `connect-src 'self'` cho WebSocket cùng origin cần xác nhận hành vi từng trình duyệt.

## 9. Phát hành và rollback
`/opt/community/releases/<ts>/{bin,web}` + symlink `current` (mẫu LMS, Phase 0 §5). Migration **expand/contract** (tương thích ngược 1 phiên bản), chạy bằng bước riêng trước khi đổi symlink, **có `pg_dump` trước migration và đã thử restore**. Rollback = đổi symlink + restart; migration không bao giờ DROP ở cùng bản phát hành với code ngừng dùng cột.

## 10. Quan sát
`tracing` JSON có `request_id`; `/healthz` (sống), `/readyz` (DB + LMS reachable); metrics Prometheus bind loopback cổng riêng; cảnh báo khi RAM khả dụng < 800 MB (Phase 0 §16); đếm kết nối WS, độ trễ hub, hàng đợi outbox.

## 11. Tính khả thi đã kiểm chứng

| Hạng mục | Kết quả | Bằng chứng |
|---|---|---|
| Bộ crate lõi biên dịch với Rust 1.97, edition 2024 | **OK**, `cargo check` 36 s | `docs/LICENSE_DEPENDENCY_REVIEW.md` |
| Cô lập community bằng RLS với role không phải owner | **OK** (5/5 ca) | `DATABASE_DESIGN.md` §7 |
| Tìm kiếm tiếng Việt không dấu | **OK** | `DATABASE_DESIGN.md` §7 |
| `post_number` đồng thời | **OK** (120/120, không trùng) | `DATABASE_DESIGN.md` §7 |
| Hiệu năng WebSocket / RAM / độ trễ | **Chưa đo** | Phase 5 |
| Hợp đồng SSO với LMS thật | **Chưa xác minh** (chưa có mã LMS) | `LMS_INTEGRATION.md` |

## 12. Rủi ro kiến trúc

| Rủi ro | Giảm thiểu |
|---|---|
| Mọi truy vấn quên `SET LOCAL app.user_id` ⇒ thấy 0 dòng (an toàn nhưng lỗi chức năng) | Transaction helper duy nhất; test tích hợp; lỗi hiển thị rõ |
| App vô tình dùng role superuser (bỏ qua RLS, **đã chứng minh**) | Cấu hình tách role; kiểm khi khởi động (`SELECT rolsuper, rolbypassrls`) và từ chối chạy |
| Mất sự kiện khi restart | Outbox bền; client `resync_required` |
| RAM VPS chung | Limit cgroup, cảnh báo, đo staging |
| Phụ thuộc thay đổi LMS | Mock LMS trong `lms-client`; hợp đồng nhỏ |
