# Tích hợp với LMS

> **Đợt mở thử dùng `community-sso` (ADR-027):** không cần sửa mã LMS. Mục 2.3 và mục 7 chỉ dùng nếu sau này LMS tự viết trang `/sso/authorize`. Ảnh đại diện dùng chung: mục 8.

**Trạng thái:** Community đã chạy theo tài liệu này với LMS giả trên PostgreSQL thật. **Chưa** ai phía LMS xác nhận và mã LMS chưa được xem. Tài liệu này viết để gửi người phụ trách LMS.

## 1. Cách làm
Community **chỉ đọc** dữ liệu LMS, qua ba đối tượng trong schema `community_export` của database LMS. Bài viết, chat và tệp nằm trong database riêng của Community (ADR-025). Community không ghi và không đọc được bảng gốc nào của LMS.

```mermaid
sequenceDiagram
  participant U as Trình duyệt
  participant C as Community
  participant L as LMS
  participant D as Database LMS
  U->>C: GET /auth/login
  C-->>U: cookie state + verifier; chuyển sang LMS ?state&challenge
  U->>L: GET /sso/authorize (đã đăng nhập LMS)
  L->>D: ghi sso_codes (SHA-256 của mã, người dùng, challenge)
  L-->>U: chuyển về Community /auth/callback?code&state
  U->>C: code + state + cookie
  C->>D: đọc sso_codes, users, enrollments (chỉ đọc)
  C-->>U: phiên Community
```

## 2. Việc cần làm phía LMS
1. **Chạy `community/deploy/lms/community_views.sql`** bằng role sở hữu các bảng LMS: tạo hai view (mục 3).
2. **Chạy `community/deploy/lms/community_export.sql`**: tạo bảng `sso_codes`, role `community_reader` và quyền đọc. Đặt mật khẩu cho role này riêng. Không sửa bảng nào đang có.
3. **Thêm một trang** `GET /sso/authorize?state=…&challenge=…`:
   - Chưa đăng nhập LMS ⇒ đăng nhập rồi quay lại đúng trang này.
   - Tài khoản đang bị khóa ⇒ từ chối.
   - `state` và `challenge` chỉ gồm chữ, số, `-`, `_`, dài 16–200 ký tự; khác thì trả 400.
   - Sinh mã ngẫu nhiên ít nhất 128 bit. Ghi `sso_codes(code_hash = SHA-256 của mã, lms_user_id, challenge)`; hạn mặc định 60 giây. Xóa các dòng đã hết hạn.
   - Chuyển tới `https://community.tuvnordvn.com/auth/callback?code=<mã>&state=<state>`. Địa chỉ này **cố định trong cấu hình LMS**, không lấy từ tham số.
   - Không ghi mã vào log.

Ví dụ chạy được: `community/crates/fake-lms`.

## 3. Hai view
**`community_export.users`**, mỗi người đúng một dòng:

| Cột | Kiểu | Ý nghĩa |
|---|---|---|
| `lms_user_id` | uuid | không bao giờ đổi |
| `display_name` | text | có thể NULL; dài quá 120 ký tự thì bị cắt |
| `role` | text | `super_admin`, `lms_admin`, `instructor`, `learner`, `org_manager` |
| `is_active` | boolean, không NULL | false = khóa. Phải gộp mọi cách khóa tài khoản của LMS |
| `org_id`, `org_name` | text | NULL nếu không thuộc đơn vị nào |

**`community_export.enrollments`**:

| Cột | Kiểu | Ý nghĩa |
|---|---|---|
| `lms_user_id` | uuid | |
| `course_id` | text | không bao giờ đổi |
| `course_name` | text | |
| `role` | text | `learner` hoặc `instructor` (vai trò **trong khóa học**) |
| `active` | boolean, không NULL | false = hết hạn hoặc đã hủy ⇒ chỉ được đọc |

Không đưa email, số điện thoại, điểm hay bất cứ cột nào khác vào view.

**Row Level Security:** view phải do role đọc được mọi dòng sở hữu và **không** bật `security_invoker`; nếu không, `community_reader` sẽ thấy view rỗng.

SQL của hai view đã viết theo cấu trúc bảng LMS ngày 2026-12-23 và đã chạy trên một bản dựng lại từ cấu trúc đó, không có dữ liệu thật. Cách lấy dữ liệu:
- `role` và `is_active` từ `profiles`; đơn vị từ `profiles.organization_id`.
- Ghi danh `active`, `completed` ⇒ còn hiệu lực. `withdrawn` hoặc trạng thái mới ⇒ chỉ đọc. Không dùng `due_at`.
- `courses.instructor_id` ⇒ giảng viên của khóa, trừ khóa còn nháp.

**Kiểm sau khi chạy** (hai cột phải bằng nhau):
```sql
SELECT (SELECT count(*) FROM public.profiles) AS lms, (SELECT count(*) FROM community_export.users) AS community;
```

**Cần người phụ trách LMS xác nhận:**
- `profiles.is_active` có phải cách khóa tài khoản duy nhất không? Nếu LMS còn khóa bằng `auth.users.banned_until` thì view phải gộp thêm.
- Người đã rút khỏi khóa được đọc tiếp cộng đồng khóa đó hay không xem được gì?

## 4. Ánh xạ trong Community
- Người đang hoạt động ⇒ thành viên cộng đồng **chung**.
- Mỗi ghi danh ⇒ cộng đồng của khóa đó; `active` ⇒ đọc và viết, ngược lại ⇒ chỉ đọc; `instructor` ⇒ điều hành.
- Đơn vị ⇒ cộng đồng của đơn vị; `org_manager` ⇒ điều hành.
- Ghi danh không còn ⇒ chỉ đọc, mất quyền điều hành.
- Quyền gán tay trong Community không bị ghi đè.
- `is_active = false` hoặc không còn trong view ⇒ khóa và thu hồi mọi phiên.

Đồng bộ 5 phút một lần cho người đã quá 15 phút chưa cập nhật, tối đa 200 người mỗi lần.

## 5. Khi LMS có sự cố
| Tình huống | Community làm gì |
|---|---|
| Database LMS ngừng, mất quyền, chậm quá 3 giây | Người đang đăng nhập dùng tiếp; đăng nhập mới báo thử lại sau; không khóa ai |
| View `users` hoặc `enrollments` không có dòng nào | Coi là LMS lỗi, không khóa và không hạ quyền ai |
| Dữ liệu một người sai (vai trò lạ, trùng dòng, NULL) | Bỏ qua người đó, ghi log |
| 5 lỗi liên tiếp | Dừng lượt đồng bộ, thử lại lượt sau |
| Quá 10% người biến mất hoặc bị khóa | Không khóa ai, báo người vận hành (ADR-023) |
| LMS đổi cấu trúc bảng | View hỏng ⇒ như dòng đầu. **Khi sửa bảng, LMS phải giữ nguyên cột của view** |

## 6. Ảnh hưởng tới LMS
- Tối đa 2 kết nối mỗi tiến trình (role bị chặn ở 4), mỗi truy vấn tối đa 3 giây, phiên chỉ đọc.
- Community **từ chối dùng** role này nếu nó là superuser, bỏ qua RLS, ghi được bảng nào đó, hay đọc được bảng gốc trong `public` hoặc `auth`.
- LMS xóa hoặc đổi bảng mà view đang dùng sẽ bị PostgreSQL chặn; phải sửa view trước.

Cấu hình phía Community: `LMS_DATABASE_URL` (tới máy khác thì bắt buộc `sslmode=verify-full`), `LMS_AUTHORIZE_URL`.

## 7. Bàn giao cho người giữ mã LMS (đợt mở thử)
Ba việc trong mã LMS, không sửa bảng nào đang có:

**1. Cấu hình**, mặc định tắt. Phát hành LMS với `off` trước, bật sau.

| Biến | Giá trị |
|---|---|
| `COMMUNITY_MODE` | `off` (mặc định), `pilot`, `all`. Giá trị lạ ⇒ coi như `off` |
| `COMMUNITY_PILOT_USERS` | danh sách `profiles.id` được thử, cách nhau bằng dấu phẩy |
| `COMMUNITY_CALLBACK_URL` | `https://community.tuvnordvn.com/auth/callback` |

**2. `GET /sso/authorize`** theo mục 2. Kiểm theo đúng thứ tự: `state`/`challenge` hợp lệ → đã đăng nhập → tài khoản còn hoạt động → được mở theo `COMMUNITY_MODE`. Người chưa được mở nhận trang thông báo, **không** sinh mã. Phản hồi có `Cache-Control: no-store` và `Referrer-Policy: no-referrer`.
```sql
DELETE FROM community_export.sso_codes WHERE expires_at < now();
-- $1 = SHA-256 (32 byte) của mã ngẫu nhiên, $2 = profiles.id của người đang đăng nhập, $3 = challenge nguyên văn
INSERT INTO community_export.sso_codes(code_hash, lms_user_id, challenge) VALUES ($1, $2, $3);
```
Role mà LMS dùng để kết nối cần `USAGE` trên schema và `INSERT, DELETE, SELECT` trên bảng này nếu nó không phải chủ sở hữu.

**3. Mục "Cộng đồng" trên menu**, trỏ tới `https://community.tuvnordvn.com/auth/login`, chỉ hiện với người được mở. Ẩn menu không thay cho việc kiểm ở `/sso/authorize`.

**Nghiệm thu** trên máy phát triển:
- [ ] `off`: không có menu; `/sso/authorize` không sinh mã.
- [ ] `pilot`: người trong danh sách vào được Community; người ngoài danh sách không vào được kể cả khi gõ thẳng địa chỉ.
- [ ] Chưa đăng nhập LMS ⇒ đăng nhập xong quay lại đúng `/sso/authorize` với `state`, `challenge` ban đầu.
- [ ] Tài khoản bị khóa ⇒ không sinh mã.
- [ ] `state` hoặc `challenge` thiếu, ngắn hơn 16 ký tự, có ký tự lạ ⇒ 400.
- [ ] Thêm tham số địa chỉ lạ vào đường dẫn ⇒ vẫn chuyển về đúng địa chỉ trong cấu hình.
- [ ] Mã không xuất hiện trong log của LMS và Caddy.

## 8. Ảnh đại diện dùng chung (ADR-028)
Ba địa chỉ trên tên miền LMS, do `community-sso` trả lời. Nhận diện bằng cookie `lms_session`; không nhận id người dùng.

| Địa chỉ | Trả về |
|---|---|
| `GET /sso/avatar` | `200 {"avatar": 1..24 hoặc null}`, `Cache-Control: no-store` |
| `PUT /sso/avatar`, thân `{"avatar": 1..24 hoặc null}`, `Content-Type: application/json` | `200 {"avatar": <giá trị mới>}` |
| `GET /sso/avatars/1.webp` … `24.webp` | ảnh WebP, không cần đăng nhập, lưu đệm 1 ngày |

Lỗi: JSON `{"code","message"}`, không chuyển hướng. `400` giá trị sai hoặc không phải JSON; `401` chưa đăng nhập LMS; `403` tài khoản bị khóa, ngoài `SSO_MODE`, hoặc gọi từ trang khác; `429` quá 120 lần xem hay 20 lần đổi mỗi phút (có `Retry-After`); `503` không hỏi được LMS hoặc database Community.

Phía LMS: hỏi lại khi trang mở và khi thẻ hiện trở lại (`visibilitychange`, `focus`). Mọi câu trả lời khác 200, kể cả 404 và 502, đều hiện chữ cái đầu tên và ẩn mục "Đổi ảnh đại diện", không báo lỗi.

## 9. Số chưa đọc cho LMS (ADR-031)
`GET https://lms.tuvnordvn.com/sso/unread`, cookie `lms_session` như mục 8. `200 {"unread": 3}`, `Cache-Control: no-store`: thông báo cộng tin nhắn chưa đọc của chính người đó. Người chưa từng vào Community hoặc ngoài `SSO_MODE`: `0`.

| Mã | Khi nào |
|---|---|
| `401` | chưa đăng nhập LMS, hoặc tài khoản LMS bị khóa |
| `403` | gọi từ trang không cùng tên miền LMS |
| `429` | quá 120 lần mỗi phút (có `Retry-After`) |
| `503` | LMS hoặc database Community lỗi, hoặc quá 1 giây |

Mọi lỗi là JSON `{"code","message"}`, không chuyển hướng. Phía LMS: hỏi khi mở trang và khi thẻ hiện trở lại, tối đa mỗi phút một lần; mọi câu trả lời khác 200 thì chỉ hiện liên kết, không hiện số.
