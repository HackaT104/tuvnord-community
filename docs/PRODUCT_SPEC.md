# PRODUCT SPECIFICATION (PRD) — TÜV NORD Learning Community

Phiên bản: 0.1-draft · Ngày: 2026-12-21 · Trạng thái: **DỰ THẢO GATE 3 — chờ phê duyệt**
Nguồn: `research/FEATURE_MATRIX.md` (Gate 2), `docs/PHASE0_AUDIT.md`, 4 báo cáo nghiên cứu trong `research/references/*/RESEARCH_REPORT.md`.
Nhãn: **Observed / Source-verified / Runtime-verified / Inferred / Proposed**. Mọi mục trong tài liệu này không có nhãn đều là **Proposed**.

## 1. Mục đích

Community là không gian trao đổi chuyên môn **độc lập về mã nguồn và cơ sở dữ liệu** với LMS (`lms.tuvnordvn.com`), dùng chung định danh qua SSO. Học viên, giảng viên, chuyên gia và auditor có thể hỏi đáp, thảo luận, chat nhóm, chia sẻ tài liệu và tìm lại kiến thức đã được thảo luận, theo từng khóa học hoặc doanh nghiệp.

## 2. Giả định Gate 3 (có thể đổi, cần bạn xác nhận)

| # | Giả định | Lý do | Nếu sai |
|---|---|---|---|
| A1 | Discord và Stack Overflow **chưa quan sát được**; thiết kế dựa trên Answer, Zulip, Discourse, Lemmy | Host bị chặn, bạn chưa quyết định | Có thể bổ sung đợt quan sát public, điều chỉnh UX |
| A2 | MVP (P3) = Q&A, forum, moderation, search, notification; **chat realtime ở P4** | Theo roadmap Phase 0 | Đảo thứ tự làm thay đổi ADR realtime sớm hơn |
| A3 | Ngôn ngữ giao diện: **tiếng Việt chính**, thuật ngữ kỹ thuật giữ tiếng Anh; chuẩn bị i18n (vi, en) | Người dùng LMS ở Việt Nam | Ảnh hưởng cấu hình FTS và bản dịch |
| A4 | Cô lập doanh nghiệp "**mềm**": kiểm quyền ở tầng ứng dụng, kèm test đối kháng | Chi phí thấp, đủ cho 1 VPS | Tenant cứng (schema/DB riêng) làm tăng độ phức tạp migration |
| A5 | Nhận diện thị giác TÜV NORD **chưa xác minh**: chưa có ảnh chụp/CSS của LMS | Không truy cập production | Design tokens (Design System) phải đối chiếu lại |
| A6 | Chưa có mã nguồn LMS: hợp đồng SSO là **đề xuất** của Phase 0, chưa xác minh trên code | Phase 0 mục 18 | SSO spec có thể đổi |

## 3. Người dùng và vai trò

| Persona | Nhu cầu chính | Vai trò LMS (`app_role`, Phase 0 §7) | Vai trò Community (Proposed) |
|---|---|---|---|
| Học viên | Hỏi khi học; xem lại câu trả lời; kết nối bạn học | `learner` | `member` |
| Giảng viên | Trả lời chính thức; dẫn dắt thảo luận khóa | `instructor` | `expert` + `moderator` của community khóa của mình |
| Chuyên gia | Trả lời theo lĩnh vực; nhận câu hỏi | (chưa có role riêng ❓) | `expert` (gán tay) |
| Auditor | Trao đổi chuyên môn đánh giá | **Chưa có trong `app_role`** ❓ | cần quyết định (xem §12) |
| Quản lý doanh nghiệp | Theo dõi cộng đồng của công ty | `org_manager` | `moderator` của community doanh nghiệp |
| Quản trị LMS | Vận hành | `lms_admin`, `super_admin` | `admin` |

Role Community được **ánh xạ lúc đăng nhập** và làm mới định kỳ qua introspect (Phase 0 §13); nguồn sự thật vẫn là LMS. Khóa tài khoản `is_active=false` ở LMS phải thu hồi session Community.

## 4. Cấu trúc sản phẩm (13 module)

| # | Module | Giai đoạn | Tóm tắt |
|---|---|---|---|
| 1 | Community Home | P3 | Cổng vào: community của tôi, câu hỏi nổi bật, hoạt động gần đây, thông báo |
| 2 | Communities | P3 | Global / theo khóa học / theo doanh nghiệp; thành viên tự đồng bộ từ LMS |
| 3 | Community Feed | P3 | Dòng hoạt động hợp nhất (câu hỏi, topic, câu trả lời được accept) |
| 4 | Group Chat | **P4** | Channel + topic, realtime, unread theo topic |
| 5 | Discussion Forum | P3 | Category, topic, post phẳng + reply_to |
| 6 | Questions & Answers | P3 | Hỏi, trả lời, vote, accept, tag, trùng lặp |
| 7 | Course Community | P3 | Community tự tạo từ khóa học; giảng viên/trợ giảng có quyền |
| 8 | Ask an Expert | P3 (Proposed) | Hỏi gửi tới chuyên gia theo tag/khóa; SLA hiển thị |
| 9 | Knowledge Hub | P3–P4 (Proposed) | Tri thức đã được xác nhận (accepted answer, tài liệu), tìm kiếm |
| 10 | Notifications | P3 | In-app; email digest để sau (Defer) |
| 11 | User Profile | P3 | Hồ sơ rút gọn từ LMS + hoạt động; không sửa danh tính ở Community |
| 12 | Community Administration | P3 | Cài đặt community, vai trò, tag, category |
| 13 | Moderation | P3 | Flag, review queue, pre-moderation, silence/suspend, modlog |

Ngoài phạm vi (**Reject/Defer** theo Gate 2): federation, plugin/theme, web-public, bot/webhook, voice/video, DM nhóm, email-in, trust level tự động TL3/TL4, MCP/AI.

## 5. Information Architecture

```
community.tuvnordvn.com
├─ /                          Community Home
├─ /c/:community              Trang community (course | org | global)
│   ├─ /feed                  Dòng hoạt động
│   ├─ /questions             Danh sách Q&A (+ /ask, /questions/:id)
│   ├─ /forum                 Category → /t/:topic
│   ├─ /chat   (P4)           Channel → topic
│   ├─ /knowledge             Knowledge Hub
│   ├─ /experts               Ask an Expert
│   └─ /manage                Quản trị community (admin/mod)
├─ /search                    Tìm kiếm toàn cục (lọc theo quyền)
├─ /notifications
├─ /u/:id                     Hồ sơ
├─ /review                    Hàng đợi kiểm duyệt (mod)
└─ /auth/callback             SSO (không có UI)
```
Điều hướng tách **ngữ cảnh community** (thanh bên trái, như Zulip/Discourse) khỏi **hành động toàn cục** (tìm kiếm, thông báo, hồ sơ). Chi tiết wireframe: `docs/WIREFRAMES.md`.

## 6. Yêu cầu phi chức năng

| Hạng mục | Yêu cầu | Nguồn / trạng thái |
|---|---|---|
| Tài nguyên | `community-api` ≤512 MB RAM, ≤1.5 vCPU; `community-db` ≤768 MB; LMS giữ ≥1.5 GiB RAM | Phase 0 §16, **Proposed** |
| Quy mô mục tiêu | 100–300 online thoải mái; 500 cần đo; 1.000 cần RAM ≥8 GiB | Phase 0 §16 (**ước tính, chưa benchmark**) |
| Bảo mật | Session HttpOnly/Secure/SameSite=Lax; CSRF; CSP chặt (không `unsafe-inline`); sanitize server-side; rate limit; origin riêng | Học từ Answer (Runtime-verified: CSP lỏng, thiếu rate limit) |
| Quyền riêng tư | Không tải avatar từ dịch vụ ngoài (gravatar); không nhúng tài nguyên bên thứ ba | Answer: gravatar rò IP (Runtime-verified) |
| Khả năng truy cập | WCAG 2.2 AA là mục tiêu; landmark `main`, nhãn cho mọi input | Answer thiếu landmark `main` và có textbox không tên (Observed) |
| Khả năng quan sát | Log JSON có `request_id`, `/healthz`, metrics bind nội bộ | Phase 0 §4, Lemmy |
| Dữ liệu | PostgreSQL riêng, SQLx migration, backup + thử restore trước go-live | Phase 0 §17 #1 (**backup LMS hiện không chạy**) |
| Phát hành | Version, rollback bằng đổi symlink hoặc image tag | Phase 0 §5 |

**Số liệu hiệu năng (p95, v.v.) chưa đặt ở đây** vì chưa có benchmark; sẽ đặt ở Phase 5 trên staging.

## 7. Chỉ số thành công (Proposed, cần chốt)

- Tỷ lệ câu hỏi có ≥1 trả lời trong 48 giờ; tỷ lệ câu hỏi có accepted answer.
- Thời gian trung vị đến câu trả lời đầu tiên theo community khóa học.
- Số học viên hoạt động hằng tuần / số học viên đã ghi danh.
- Tỷ lệ flag được xử lý trong 24 giờ.
- Số sự cố rò rỉ chéo community = **0** (đo bằng bộ test đối kháng).

## 8. Phụ thuộc vào LMS (cần thay đổi LMS tối thiểu — Phase 0 §13)

1. Trang `GET /sso/authorize`: cần session hợp lệ, sinh mã một lần (60 giây).
2. Hai view chỉ đọc `community_export.users` và `community_export.enrollments`.
3. Bảng `community_export.sso_codes` + role `community_reader`.
4. Nguồn **enrollment** và **organization** cho membership (đọc `enrollments`, `profiles.organization_id`) qua view chỉ đọc trong database LMS (ADR-025, thay phương án introspect).
5. Chưa xác minh: cookie thực tế, thời hạn session, role DB của app (Phase 0 §18). Chờ mã nguồn LMS.

## 9. Rủi ro chính

| Rủi ro | Mức | Giảm thiểu |
|---|---|---|
| Rò rỉ dữ liệu chéo công ty/khóa | Cao | Policy tập trung + scope SQL + test đối kháng (list, search, notification, realtime, permalink) |
| XSS qua Markdown | Cao | Sanitize allowlist server-side, CSP chặt, không `dangerouslySetInnerHTML` |
| Spam/lạm dụng khi không có rate limit | TB | Rate limit theo user+IP từ P2; pre-moderation cho user mới |
| Quá tải RAM VPS chung với LMS | TB | Limit container, giám sát, build ngoài VPS |
| Tìm kiếm tiếng Việt kém | TB | Thử nghiệm FTS (`unaccent`, `simple`, `pg_trgm`) trước khi chốt ADR |
| Phụ thuộc vào thay đổi LMS | TB | Hợp đồng SSO tối thiểu; staging LMS |
| Backup LMS không chạy (Phase 0 §17 #1) | Cao | Xử lý trước khi triển khai (ngoài phạm vi Community) |

## 10. Giấy phép

Chỉ viết lại độc lập từ nghiên cứu. Không sao chép code từ Discourse (GPL) hay Lemmy / realworld-axum-sqlx (AGPL). Chi tiết: `research/FEATURE_MATRIX.md` §3.

## 11. Chấp nhận Gate 3

Gate 3 đạt khi bạn duyệt: PRD này, `FEATURE_SPEC.md`, `USER_FLOWS.md`, `WIREFRAMES.md`, `DESIGN_SYSTEM.md`, và trả lời các câu hỏi ở §12.

## 12. Câu hỏi mở

1. **Auditor** có vai trò riêng trong LMS không? Nếu không, ánh xạ vào `expert` bằng cờ gán tay?
2. **Chuyên gia** được gán ở đâu: LMS hay Community admin?
3. Community **doanh nghiệp** đặt theo `organization_id`; một học viên thuộc nhiều tổ chức thì sao?
4. Học viên **hết hạn khóa/hủy ghi danh**: giữ đọc, hay mất quyền truy cập community khóa?
5. Nội dung do học viên đăng có **giữ lại** khi tài khoản LMS bị xóa? (tuân thủ dữ liệu)
6. Cần **ảnh chụp/CSS/brand guideline** của LMS để xác nhận Design System (giả định A5).
