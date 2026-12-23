# IMPLEMENTATION PLAN — Phase 2 (GATE 5) · Proposed, chờ duyệt

Gate 4 đã được duyệt. Tài liệu này là điều kiện để bắt đầu viết mã. **Chưa có mã nào được viết; VPS/LMS/DNS không bị đụng.**

## 1. Giả định chốt để bắt đầu (bạn có thể đổi)
- Giữ **sqlx 0.8 / tower-http 0.6 / utoipa 5** (không nâng major khi chưa có test).
- Repo sản phẩm mới tách khỏi `research/`: thư mục `community/` (cùng git repo hoặc repo riêng — **cần bạn chọn**).
- Phát triển và test hoàn toàn trong container/CI với **PostgreSQL thật** (cần Docker daemon hoặc cài PG qua apt/binaries như đã làm; môi trường này không có Docker daemon). **Mock LMS**, dữ liệu giả.
- SSO thật với LMS **không** nằm trong Phase 2; chỉ hợp đồng + mock.
- Không deploy; không staging trên VPS hiện tại.

## 2. Phạm vi Phase 2 (nền tảng)
| # | Hạng mục | Tiêu chí hoàn thành (kiểm chứng được) |
|---|---|---|
| 2.1 | Workspace, `rust-toolchain.toml`, clippy/fmt, `deny.toml`, CI (build `--locked`) | CI xanh; `cargo deny` + `cargo audit` chạy |
| 2.2 | Migrations từ `schema_draft.sql` (chia nhỏ, 3 role) | migrate lên DB trống; kiểm role khởi động từ chối superuser |
| 2.3 | `domain`: ID, lỗi, policy thuần + unit test bảng quyết định | test đủ ma trận role × hành động |
| 2.4 | `store`: transaction helper `SET LOCAL app.user_id`, pool | **test tích hợp RLS qua pool SQLx** (khép giới hạn Gate 4) |
| 2.5 | `api`: router, middleware (request_id, limit, timeout, CSRF/Origin), `/healthz` `/readyz`, AppError | test HTTP; 404 thống nhất |
| 2.6 | identity: session (hash), SSO SP-initiated với **mock LMS** | test replay/sai chữ ký/state/hết hạn |
| 2.7 | rate limit PG, outbox + dispatcher + advisory lock | test chạy 2 worker không xử lý trùng |
| 2.8 | Benchmark nền: RLS overhead, FTS trên dữ liệu giả ~100k câu hỏi | số đo ghi vào `docs/benchmarks/` thay giá trị khởi điểm |
| 2.9 | Frontend skeleton: Vite+TS+Tailwind+shadcn, token từ DESIGN_SYSTEM, trang đăng nhập/khung | build, lint, a11y axe cơ bản |

Ngoài phạm vi Phase 2: Q&A/Forum/Chat (P3–P4), upload, triển khai.

## 3. Quy tắc làm việc
- Mỗi hạng mục = một nhánh/PR nhỏ, có test; báo cáo kết quả thật (kể cả thất bại).
- Không chép mã GPL/AGPL; không commit secrets/dữ liệu cá nhân; `.sqlx` commit được.
- 11 skill nội bộ: chỉ tạo khi bạn duyệt (hiện là bản đề xuất).
- Điểm dừng: sau 2.4 (RLS qua pool) và sau 2.8 (số đo) tôi báo cáo trước khi tiếp.

## 4. Rủi ro & cách xử lý
| Rủi ro | Xử lý |
|---|---|
| Không có Docker daemon ở đây | dùng PG binaries cài tạm như Gate 4; CI dùng service container |
| RLS chậm hơn dự kiến | benchmark 2.8; phương án: policy dựa session variable đơn giản, index `community_id` |
| LMS chưa có endpoint SSO | mock; xin người vận hành LMS đồng thiết kế riêng |
| Network allowlist | chỉ dùng crates.io/npm/github (đã OK) |

## 5. Cần bạn quyết định để bắt đầu
1. Duyệt GATE 5 (phạm vi 2.1–2.9) — hoặc chỉnh.
2. Repo: thư mục `community/` trong repo hiện tại hay repo GitHub riêng (tên?).
3. Cho phép tạo 11 skill nội bộ trong `.claude/skills/` của dự án?
