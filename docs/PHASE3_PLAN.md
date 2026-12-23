# PHASE 3 PLAN — Q&A, Forum, Search, Moderation, Notification (GATE: chờ duyệt)

Phiên bản 0.1-draft · **Proposed.** Phase 2 đã kết thúc (xem `PHASE2_PROGRESS.md`). Không ước lượng thời gian (chưa có dữ liệu năng suất; sẽ báo vận tốc thực sau lát cắt đầu). Chưa viết mã Phase 3.

## 1. Mục tiêu và phạm vi
**Mục tiêu:** người dùng đã đăng nhập (mock LMS) hỏi/đáp, vote, accept, thảo luận forum, tìm kiếm, nhận thông báo; moderator xử lý flag; tất cả cô lập theo community và có test.
**Trong phạm vi (theo PRD §modules 1–13, FEATURE_SPEC):** FS-COM-01, FS-QA-01…08, FS-FO-01, FS-SR-01, FS-NT-01, FS-MD-01…03, FS-SEC-01/02 (nối vào handler), FS-ID-02 (nối policy vào API).
**Ngoài phạm vi:** chat realtime/WebSocket, upload, email digest, Ask an Expert và Knowledge Hub đầy đủ (chỉ chừa móc: cờ `expert_requested`, lọc accepted), nested comment, synonym tag, triển khai VPS, LMS thật.

## 2. Quyết định cần bạn chốt TRƯỚC khi bắt đầu (chặn thiết kế)
| # | Vấn đề | Đề xuất mặc định của tôi | Nếu bạn không trả lời |
|---|---|---|---|
| D1 | FTS dưới RLS chậm ≈2,5× (BENCHMARK_2_8) | Mặc định tìm **trong một community**; tìm toàn cục là tùy chọn, vẫn dưới RLS (≈70 ms @100k câu hỏi). Không bỏ RLS cho search | Áp dụng đề xuất |
| D2 | Auditor/Chuyên gia lấy vai trò ở đâu (PRD §12.1–2) | Chuyên gia gán trong Community (`memberships.role='expert'`) bởi admin community; Auditor = `expert` gán tay | Áp dụng đề xuất |
| D3 | Hết hạn/hủy ghi danh (PRD §12.4) | Giữ **đọc** (`access='readonly'`), mất quyền ghi | Áp dụng đề xuất |
| D4 | Xóa tài khoản LMS (PRD §12.5) | Nội dung giữ, tác giả hiển thị "Người dùng đã xóa" (ẩn danh hóa) | Áp dụng đề xuất; **cần xác nhận pháp lý/DPO** trước go-live |
| D5 | Repo git cho `community/` | Một repo chứa `community/` (+ `docs/` nếu bạn muốn) | CI không chạy được; mọi test chỉ chạy cục bộ |
| D6 | Brand/CSS LMS (giả định A5) | Giữ token tạm | Tiếp tục với token tạm |
| D7 | Cho phép tạo 11 skill nội bộ | Tạo dần theo lát cắt, mỗi skill kèm tiêu chí kiểm tra | Không tạo |

## 3. Nợ từ Phase 2 phải xử lý ở lát cắt 0
- Nạp `Actor` cho policy từ DB (user + sanction + membership) và nối `domain::policy` vào API; test chặn truy cập chéo community qua HTTP.
- Nối rate limit (tạo bài, vote, đăng nhập theo IP/user) và `Idempotency-Key` vào handler.
- Tích hợp Markdown → sanitize (`pulldown-cmark` + `ammonia`), test payload XSS tiêu chuẩn.
- Pipeline OpenAPI (`utoipa`) + sinh kiểu TS; kiểm khớp trong CI.
- Đặt LMS client thật sau trait `LmsClient` (chỉ khi hợp đồng được người vận hành LMS xác nhận; ngoài ra giữ mock).
- Chạy CI thực tế trên PG 17; ghim SHA actions; test RLS cho **toàn bộ 7 bảng** có policy (mới test `questions`).
- Cân nhắc tách policy `community_write` thành INSERT/UPDATE/DELETE (không tăng tốc, nhưng bớt nhánh OR) — chỉ làm nếu có lý do.

## 4. Lát cắt dọc (mỗi lát: migration → store → service+policy → API → UI → test → tài liệu)
| Lát | Nội dung | Tiêu chí chấp nhận chính (kiểm chứng được) |
|---|---|---|
| S0 | Nợ §3 + khung `services`/`api` module theo ADR-002 | Test HTTP: user X không thấy/không ghi được dữ liệu community Y (404 thống nhất); XSS suite sạch; rate limit trả 429 |
| S1 | Community & membership: danh sách community của tôi, đồng bộ membership từ mock LMS, vai trò, readonly | Mất membership ⇒ mất quyền ngay ở request kế tiếp; `valid_to` được tôn trọng |
| S2 | Q&A lõi: hỏi, trả lời, bình luận 1 cấp, sửa/xóa mềm, revision | Đủ AC FS-QA-01/02/08; `answers(question_id)` dùng index; idempotency không nhân bản |
| S3 | Vote + accept + tag | Đua 2 request ⇒ 1 bản ghi; `score` = tổng votes (test thuộc tính); accept chỉ đúng vai trò, FK ngăn accept chéo (đã chứng minh ở schema) |
| S4 | Forum: category, topic, post, like, bookmark, trạng thái | `post_number` liên tục dưới ghi đồng thời qua API; topic `closed` từ chối post |
| S5 | Tìm kiếm + gợi ý trùng + cú pháp (`tag:`, `user:`, `is:answered`) | "kiem toan" khớp "kiểm toán"; luôn lọc quyền; đo lại độ trễ trên API thật, ghi vào benchmark |
| S6 | Notification (outbox → worker) + mention + mức theo dõi | Worker chết/khởi động lại không mất/không nhân đôi; không thông báo cho người mất quyền |
| S7 | Moderation: flag + snapshot, review queue, pre-mod, silence/suspend, modlog | Mọi hành động mod có modlog trong cùng transaction (test); sửa bài sau report không đổi snapshot |
| S8 | UI: Home, Community, danh sách/chi tiết câu hỏi, soạn câu hỏi, forum, tìm kiếm, thông báo, hàng đợi mod | Wireframe 1–10; axe WCAG AA sạch; bàn phím; kiểm thử dấu tiếng Việt |
| S9 | Hardening Phase 3: dữ liệu seed giả quy mô thực, benchmark API, rà soát bảo mật theo SECURITY.md, tài liệu | Báo cáo số đo + danh sách tồn đọng |

Thứ tự: S0 → S1 → S2 → S3 → (S4 ∥ S5) → S6 → S7 → S8 (UI đi kèm từng lát ở mức tối thiểu, S8 hoàn thiện) → S9.

## 5. Điểm dừng báo cáo (không tự đi tiếp)
Sau S0, sau S3 (Q&A hoàn chỉnh), sau S7 (đủ chức năng), sau S9. Mỗi lần báo: kết quả test thật, số đo, hạn chế, quyết định cần bạn.

## 6. Chiến lược kiểm thử
- Domain: unit + property test cho policy và score/vote.
- Store/API: test tích hợp với PG thật (PG 17 trong CI), mỗi lát có test cô lập community.
- Frontend: vitest cho component, Playwright cho luồng chính + axe.
- Không dùng dữ liệu học viên thật; seed giả (`bench/seed.sql` mở rộng).
- Test bị bỏ qua vì thiếu môi trường làm CI đỏ (đã cấu hình).

## 7. Rủi ro
| Rủi ro | Giảm thiểu |
|---|---|
| FTS dưới RLS chậm hơn ở quy mô lớn | D1; đo lại ở S5/S9; phương án worker-search chỉ với ADR + test cô lập |
| Hợp đồng LMS chưa xác nhận | Mock + trait; SSO thật ngoài Phase 3 |
| Phạm vi lớn | Lát cắt dọc, điểm dừng; Defer những gì ghi ở §1 |
| Bản major rất mới của toolchain frontend | Khóa lockfile; theo dõi CI; nâng cấp có chủ đích |
| Nội dung tiếng Việt/dấu | Test bắt buộc ở S5, S8 |
| RAM VPS | Chưa triển khai; đo RAM trong benchmark S9 (chưa có số) |

## 8. Định nghĩa hoàn thành Phase 3
Mọi AC của S0–S9 đạt có bằng chứng; `cargo test`/vitest/Playwright xanh trong CI (PG 17); `cargo deny/audit`, `npm audit` sạch hoặc có ngoại lệ ghi lý do; tài liệu cập nhật (OpenAPI, DATABASE_DESIGN, SECURITY); báo cáo tồn đọng trung thực. **Không** gồm triển khai production.
