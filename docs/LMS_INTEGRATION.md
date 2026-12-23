# LMS INTEGRATION (Gate 4, Proposed)

**Trạng thái bằng chứng:** chỉ có Phase 0 audit (Observed ở mức hạ tầng). Mã nguồn LMS và endpoint thực **chưa được xem**; mọi endpoint dưới đây là **Proposed** và phải được xác nhận/đồng thiết kế với người vận hành LMS. Không truy cập LMS production.

## 1. Luồng SSO (SP-initiated)
```mermaid
sequenceDiagram
  participant U as Browser
  participant C as Community API
  participant L as LMS
  U->>C: GET /auth/login
  C-->>U: Set-Cookie __Host-sso_state; 302 LMS /sso/authorize?state&challenge&redirect
  U->>L: (đã đăng nhập LMS) authorize
  L-->>U: 302 Community /auth/callback?code (dùng 1 lần, TTL<=60s)
  U->>C: GET /auth/callback?code&state
  C->>C: so state với cookie
  C->>L: S2S POST /sso/exchange {code, verifier} + HMAC(timestamp,nonce,body)
  L-->>C: {lms_user_id, name, role, org, enrollments[], is_active}
  C->>C: upsert user + memberships; tạo session
  C-->>U: Set-Cookie __Host-community_session; 302 /
```
Khác Phase 0 (IdP-initiated): bắt đầu từ Community để chống login CSRF. LMS cần thêm 2 endpoint (authorize-redirect, exchange) — **thay đổi LMS, phải được người vận hành duyệt riêng**.

## 2. Dữ liệu đồng bộ
user (id, tên hiển thị, email nếu được phép, role, tổ chức, is_active), enrollments (course_id, trạng thái). Đồng bộ định kỳ 5–15 phút qua introspect HMAC; user inactive → thu hồi session. Không đồng bộ điểm/nội dung SCORM.

## 3. Chế độ lỗi
| Tình huống | Hành vi |
|---|---|
| LMS không phản hồi lúc login | thông báo thử lại; không tạo session |
| LMS lỗi khi đồng bộ | giữ membership cũ, hết hạn mềm sau TTL, cảnh báo |
| Rotate khóa HMAC | hỗ trợ 2 khóa song song (kid) |
| Lệch đồng hồ | cho phép ±60 s; NTP |
| User bị xóa/khóa ở LMS | `is_active=false` → khóa session |

## 4. Kiểm thử
Mock LMS (crate `lms-client` feature `mock`) với dữ liệu giả; test replay, sai chữ ký, code hết hạn, state sai. **Không dùng tài khoản học viên thật.**

---
## Phụ lục S1 — Dữ liệu hồ sơ/ghi danh (PROPOSED, đã dùng trong mock; chưa xác nhận với LMS)

`exchange` (đổi code) và `introspect` (đồng bộ định kỳ, ký HMAC) cùng trả:
```json
{ "lms_user_id": "uuid", "display_name": "…", "role": "super_admin|lms_admin|instructor|learner|org_manager",
  "is_active": true,
  "organization": { "org_id": "…", "name": "…" },
  "enrollments": [ { "course_id": "…", "course_name": "…", "role": "learner|instructor", "active": true } ] }
```
Ánh xạ trong Community:
- Mọi người dùng `is_active` ⇒ member (full) của community **chung**.
- Mỗi `enrollment` ⇒ community `course` (tự tạo theo `course_id`, tên cập nhật theo LMS); `active` ⇒ `full`, ngược lại ⇒ `readonly` (D3); `instructor` đang active ⇒ `moderator` trong community đó.
- `organization` ⇒ community `organization`; role LMS `org_manager` ⇒ `moderator`.
- Không còn trong dữ liệu LMS ⇒ **readonly + member** (giữ đọc, mất ghi và quyền điều hành).
- Membership `manual` (expert/admin gán tay, D2) **không** bị đồng bộ ghi đè.
- `is_active=false` ⇒ `users.status='lms_disabled'` và thu hồi mọi phiên; `introspect` NotFound ⇒ `deleted` + thu hồi phiên (ẩn danh hóa nội dung chờ D4/pháp lý).
Chu kỳ đồng bộ khởi điểm: 5 phút/lần cho người dùng quá 15 phút chưa đồng bộ, tối đa 200/lần, khóa advisory ngăn chạy trùng. **Chưa biết** LMS có thể phục vụ tải này không, hay có webhook thay đổi ghi danh.
