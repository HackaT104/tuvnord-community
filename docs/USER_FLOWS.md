# USER FLOWS — TÜV NORD Learning Community

Phiên bản: 0.1-draft · Tất cả luồng là **Proposed**, dựa trên `FEATURE_SPEC.md`. Dấu ⚠ = nhánh lỗi/biên cần kiểm thử.

## 1. Đăng nhập SSO từ LMS (FS-ID-01)
Nền: hợp đồng đề xuất ở Phase 0 §13 (**chưa xác minh trên mã nguồn LMS**).

```mermaid
sequenceDiagram
  participant U as Browser
  participant L as LMS
  participant C as Community API
  U->>L: Bấm "Community" (đã có lms_session)
  L->>L: Sinh code 1 lần + state, TTL ngắn
  L-->>U: 302 community/auth/callback?code&state
  U->>C: GET /auth/callback
  C->>C: Kiểm state
  C->>L: POST internal/sso/exchange {code,state} (HMAC)
  alt code hợp lệ & is_active
    L-->>C: {lms_user_id, name, role, org_id}
    C->>C: Upsert community_users, tạo session
    C-->>U: Set-Cookie + 302 /
  else ⚠ code hết hạn / đã dùng / state sai
    C-->>U: Trang lỗi "Quay lại LMS"
  else ⚠ is_active=false
    C-->>U: Thông báo tài khoản bị khóa
  end
  loop Định kỳ
    C->>L: introspect(user_id)
    L-->>C: is_active, role, enrollments
    C->>C: Cập nhật membership / thu hồi session nếu bị khóa
  end
```

## 2. Hỏi → Trả lời → Accept → Tri thức (FS-QA-01..04, FS-KH-01)

```mermaid
flowchart TD
  A[Học viên mở /c/khoa/questions/ask] --> B[Gõ tiêu đề]
  B --> C{Có câu hỏi tương tự?}
  C -- có --> D[Hiện gợi ý, xem câu hỏi cũ]
  D -- đã đủ --> Z[Kết thúc: dùng câu trả lời cũ]
  D -- vẫn muốn hỏi --> E
  C -- không --> E[Nhập nội dung + chọn tag + tuỳ chọn gửi tới chuyên gia]
  E --> F[Xem trước phía server]
  F --> G{Gửi}
  G -- ⚠ rate limit --> G1[429: hiển thị thời gian chờ, giữ nội dung]
  G -- ⚠ mạng lỗi --> G2[Giữ nháp, thử lại cùng Idempotency-Key]
  G -- ok --> H{Pre-moderation?}
  H -- có --> H1[status=pending, mod duyệt] --> I
  H -- không --> I[Câu hỏi hiển thị]
  I --> J[Thông báo chuyên gia/giảng viên/người theo dõi tag]
  J --> K[Người khác trả lời, bình luận, vote]
  K --> L{Tác giả/mod/expert accept?}
  L -- có --> M[Đánh dấu accepted, thông báo, đưa vào Knowledge Hub]
  L -- chưa --> K
  M --> N[Tìm thấy qua Search / Knowledge Hub]
```

## 3. Topic diễn đàn có kiểm duyệt (FS-FO-01, FS-MD-02)

```mermaid
flowchart TD
  A[Mở category] --> B{Quyền category}
  B -- readonly --> B1[Chỉ đọc, ẩn nút tạo]
  B -- full/create_post --> C[Tạo topic]
  C --> D{User mới hoặc category bật pre-mod?}
  D -- có --> E[pending: chỉ tác giả + mod thấy]
  E --> F{Mod}
  F -- duyệt --> G[Hiển thị]
  F -- từ chối --> H[removed + modlog + thông báo tác giả]
  D -- không --> G
  G --> I[Reply / like / bookmark]
  I --> J{Topic closed?}
  J -- có --> J1[⚠ từ chối post mới, trừ mod]
```

## 4. Flag → Review → Xử phạt (FS-MD-01, FS-MD-03)

```mermaid
flowchart TD
  A[Người dùng báo cáo bài] --> B[Lưu snapshot nội dung + lý do]
  B --> C[Tạo review_item]
  C --> D{Vượt ngưỡng auto-hide?}
  D -- có --> E[Ẩn bài, thông báo tác giả, vẫn cần mod xác nhận]
  D -- không --> F
  E --> F[Mod mở /review]
  F --> G{Quyết định}
  G -- bỏ qua --> H[Đóng item + modlog]
  G -- gỡ bài --> I[removed + modlog]
  G -- silence/suspend --> J[Đặt expires_at + lý do + modlog]
  I --> K[Thông báo tác giả]
  J --> K
  J --> L[⚠ Kiểm expires_at lúc đọc, không chờ job]
```

## 5. Chat: gửi, mất mạng, nối lại (FS-CH-01/02, P4)

```mermaid
sequenceDiagram
  participant B as Browser
  participant S as Community (WS hub)
  B->>S: POST /ws/ticket (cookie)
  S-->>B: ticket 1 lần
  B->>S: WS hello{ticket,last_event_id}
  S->>S: Kiểm Origin + ticket
  B->>S: subscribe(channels)   %% đăng ký TRƯỚC
  B->>S: GET /snapshot        %% đọc SAU
  S-->>B: event{id=…}  (áp lại event đến lúc đọc)
  B->>S: send{topic, body, idempotency_key}
  S->>S: Ghi DB + outbox (1 transaction)
  S-->>B: event (sau commit)
  Note over B,S: ⚠ Mất mạng
  B->>S: WS hello{ticket mới,last_event_id=N}
  alt N còn trong ring buffer
    S-->>B: replay N+1…
  else N ngoài buffer
    S-->>B: resync_required
    B->>S: GET /snapshot rồi subscribe lại
  end
  Note over B,S: ⚠ Client chậm: hàng đợi gửi đầy → ngắt kết nối
```

## 6. Community khóa học: vào và rời (FS-COM-01, FS-ID-02)

```mermaid
flowchart TD
  A[LMS: học viên ghi danh khóa] --> B[Community introspect nhận enrollment]
  B --> C[Tạo membership source=lms_enrollment]
  C --> D[Community khóa xuất hiện trong 'của tôi']
  D --> E[Học viên hỏi/đáp]
  F[LMS: hủy ghi danh / hết hạn] --> G[Introspect: enrollment mất]
  G --> H{Chính sách §12.4 PRD: chưa quyết}
  H -- giữ đọc --> I[membership readonly]
  H -- mất quyền --> J[⚠ revoke: list, search, notification, realtime đều ngừng]
```

## 7. Ask an Expert (FS-EX-01, Proposed)

```mermaid
flowchart TD
  A[Người dùng chọn 'Hỏi chuyên gia'] --> B[Chọn tag/khóa → hệ thống chọn nhóm chuyên gia có quyền]
  B --> C[Tạo câu hỏi công khai trong community + gắn 'chờ chuyên gia']
  C --> D[Thông báo nhóm chuyên gia]
  D --> E{Chuyên gia trả lời trong thời gian dự kiến?}
  E -- có --> F[Nhãn 'trả lời chính thức', người hỏi có thể accept]
  E -- không --> G[Hiển thị thời gian chờ; mod có thể gán lại]
```

## 8. Các trạng thái dùng chung

| Trạng thái | Quy tắc |
|---|---|
| Loading | Skeleton giữ bố cục; không nhảy layout |
| Empty | Giải thích + hành động chính (vd. "Chưa có câu hỏi — hãy đặt câu hỏi đầu tiên") |
| Lỗi mạng | Giữ nội dung người dùng đã nhập; nút "Thử lại" |
| Không có quyền / không tồn tại | Cùng một trang 404-giống (không lộ sự tồn tại) |
| 429 | Hiển thị thời gian chờ từ `Retry-After` |
| Offline (chat, P4) | Dải trạng thái "Đang kết nối lại…", tin gửi chờ trong hàng đợi cục bộ |
