# PHASE 2 — Tiến độ (checkpoint sau 2.4)

| # | Trạng thái | Bằng chứng |
|---|---|---|
| 2.1 Workspace/CI | **Một phần**: workspace, toolchain 1.97.0, clippy `-D warnings`, fmt, `cargo deny` (advisories/bans/licenses/sources OK), `cargo audit` (2 ngoại lệ có lý do) | CI pipeline (file workflow) **chưa viết**; `--locked` build chưa chạy trong CI |
| 2.2 Migrations/role | **Xong ở mức dev**: `migrations/0001_init.sql` chạy bằng `sqlx::migrate!` lên DB trống; `deploy/db/roles.sql`, `grants.sql` | chưa tách migration nhỏ; chưa test lên PG 17 |
| 2.3 Policy | **Xong**: `domain::policy`, 10 unit test (role×hành động, readonly, hidden/deleted, sanction, super_admin) | ma trận do tôi tự định nghĩa — **cần bạn xác nhận quy tắc nghiệp vụ** |
| 2.4 store + RLS qua pool | **Xong**: `Db::begin_as`, `assert_role_safe`; test tích hợp qua pool SQLx: 1/1/2/0/0 dòng, không rò `SET LOCAL` giữa transaction trên cùng kết nối (pool 1 kết nối), insert/update chéo community bị chặn, superuser bị từ chối | `crates/store/tests/rls.rs` |
| 2.5–2.9 | Chưa bắt đầu | |

Chạy test tích hợp: `TEST_ADMIN_URL=postgres://postgres@127.0.0.1:55432/postgres TEST_HOST_PORT=127.0.0.1:55432 cargo test -p store` (không đặt biến ⇒ test bị bỏ qua có cảnh báo).
Giới hạn: PG 16.15 (không phải 17); test RLS mới trên `questions`; seed bằng superuser vì FORCE RLS áp dụng cả owner.

---
## Cập nhật sau 2.5–2.8

| # | Trạng thái | Bằng chứng |
|---|---|---|
| 2.5 API | **Xong (mức nền)**: router, `request_id`, giới hạn body 1 MiB, timeout 30 s, kiểm `Origin` cho POST/PUT/PATCH/DELETE, `AppError` (404 thống nhất), `/healthz`, `/readyz`, `/api/me`, `/api/logout`; `main` từ chối role superuser/BYPASSRLS | `crates/api/tests/sso_flow.rs` |
| 2.6 SSO + session (mock LMS) | **Xong với mock**: state cookie `__Host-` + PKCE (S256) + exchange HMAC; code 1 lần/TTL 60 s; session lưu SHA-256, idle 60 phút, tuyệt đối 8 h; user LMS inactive bị từ chối/mất phiên; kiểm login-CSRF (code nạn nhân + state kẻ tấn công ⇒ 400); HMAC replay/chữ ký/hết hạn (unit test) | 7 test HTTP+DB + 3 unit test, đều đạt. **Chưa có LMS client thật** (hợp đồng chưa xác nhận); `main` hiện nối mock |
| 2.7 Rate limit + outbox | **Xong**: rate limit cửa sổ **cố định** (lệch ADR-012 "trượt", đã ghi chú); 50 yêu cầu đồng thời/limit 10 ⇒ đúng 10 được phép; outbox: 2 dispatcher × 300 sự kiện ⇒ mỗi sự kiện đúng 1 lần, đúng thứ tự id; backoff, MAX_ATTEMPTS=10, rollback cùng transaction | `crates/store/tests/jobs.rs` (4 test). Chưa chứng minh được hai dispatcher **thực sự tranh chấp** (test không khẳng định NotLeader từng xảy ra) |
| 2.8 Benchmark | **Xong**, xem `docs/benchmarks/BENCHMARK_2_8.md` | **Phát hiện: FTS toàn cục dưới RLS chậm ≈2,5× (Seq Scan)** |

Tổng: `cargo test --workspace` (có PG) — domain 10, api 3+7, store 1+4; clippy `-D warnings`, fmt, `cargo deny` sạch.
Còn thiếu so với kế hoạch: file CI, build `--locked` trong CI, 2.9 (frontend skeleton) chưa làm theo yêu cầu "2.5–2.8".

---
## Cập nhật: 2.9 và CI

| # | Trạng thái | Bằng chứng |
|---|---|---|
| 2.9 Frontend skeleton | **Xong**: Vite + React 19 + TS (strict) + Tailwind 4 (token từ DESIGN_SYSTEM, sáng/tối theo `prefers-color-scheme`), Button kiểu shadcn viết tay (cva + Radix Slot; **không** chạy shadcn CLI), khung trang có skip link, landmark `main`, trạng thái đang tải/lỗi/chưa đăng nhập, nút "Đăng nhập" → `/auth/login` | `npm run lint/typecheck/test/build` sạch; vitest 4 test; Playwright 6 test: **axe WCAG 2 A/AA + 2.1 AA** đạt ở 2 trạng thái × 2 giao diện, bàn phím (skip link), hiển thị dấu tiếng Việt. Đối chứng âm tính: axe bắt được chữ tương phản thấp (`color-contrast`) |
| CI | **Đã viết, chưa chạy trên GitHub** (`community/.github/workflows/ci.yml`): job Rust (fmt, clippy `-D warnings`, test trên **PostgreSQL 17** service, **fail nếu test bị bỏ qua**, build release `--locked`), job supply-chain (`cargo deny`, `cargo audit`), job web (lint, typecheck, test, build, `npm audit`, Playwright axe) | `actionlint` sạch; các lệnh tương đương đã chạy cục bộ (release build 1m56s OK). **Chưa kiểm chứng được:** hành vi thực trên runner, PostgreSQL 17 (test mới chạy trên 16.15) |

Giới hạn: màn hình mới là khung, chưa có trang Q&A/Forum; token màu vẫn là đề xuất tạm; actions ghim theo tag chính (v4), **chưa ghim SHA** (nên làm trước khi dùng thật); file workflow đặt ở `community/.github/` — nếu repo gốc là thư mục cha phải chuyển lên gốc repo và đổi `working-directory`; phiên bản npm mới nhất theo lockfile (vite 8, TS 6, vitest 5, eslint 10) chưa được đánh giá tương thích dài hạn; chưa có `LICENSE`/NOTICE cho frontend.

---
## Kết thúc Phase 2 (được duyệt)
Còn nợ chuyển sang Phase 3 (không bị che giấu): LMS client thật (hợp đồng chưa xác nhận), CI chưa chạy trên GitHub/PG 17, FTS dưới RLS chậm ≈2,5× (quyết định ở PHASE3_PLAN §2), actions chưa ghim SHA, `main` đang nối mock LMS, rate limit/outbox chưa được nối vào handler nào, brand/token tạm.
