# RUST SKILLS — Quyết định (Gate 4)

Nguồn: `research/references/rust-skills/RESEARCH_REPORT.md` (subagent; đã kiểm chứng một phần — mục "Chưa kiểm chứng" bên dưới).

| Repo | Giấy phép | Quyết định |
|---|---|---|
| full-stack-skills (rust-web, rust-web-security, rust-database, rust-concurrency, rust-observability, rust-testing, rust-code-review) | Apache-2.0 (+ thông báo MIT bên thứ ba trong 4 skill) | **Adapt** — chọn 7 skill, chỉnh cho axum 0.8, giữ notice |
| adxptived/Rust-Skills (rust-axum + WebSocket) | MIT | **Adapt/viết lại**, không cài nguyên trạng (có ví dụ axum cũ) |
| actionbook rust-skills | Không có LICENSE trong checkout | **Reject**: hook `UserPromptSubmit` matcher rộng, `.mcp.json` chạy `npx -y @actionbookdev/mcp@latest`, `rm -rf ~/.claude/skills/*` (đã xác minh trực tiếp) |
| rust-anything | MIT | **Reject**: CLI migration, không phải hướng dẫn Rust |

**Chưa kiểm chứng độc lập:** `setup.sh` thêm quyền `Bash(agent-browser *)`; các lỗi axum 0.8 (`axum::Server::bind`, `/:id`) — grep chỉ xác nhận `#[async_trait]` ở `rust-axum/references/routing_extractors.md:90`; "không LICENSE trong lịch sử git" (clone depth-1 không đủ để kết luận).
Không repo nào bao phủ forum/Q&A, fan-out chat, SSO LMS → cần skill nội bộ (xem `skills-proposal/`).
Không cài skill bên thứ ba vào môi trường làm việc khi chưa duyệt; chỉ chép nội dung đã rà soát vào skill nội bộ.
