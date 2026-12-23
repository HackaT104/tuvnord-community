# DESIGN SYSTEM — TÜV NORD Learning Community

Phiên bản: 0.5-draft · **Proposed.** Theo UI kit và ảnh mẫu người dùng gửi (trang chủ, Messages, Avatar Studio). Kit tự ghi rõ các giá trị của nó là tham chiếu gần đúng, **không phải brand guideline chính thức**.

## 1. Nguyên tắc
Chuyên nghiệp, sạch, học thuật, doanh nghiệp, đồng nhất với LMS, dễ truy cập (WCAG 2.2 AA là mục tiêu). Mật độ nội dung vừa phải: đọc dài (Q&A, forum) thoáng, chat gọn hơn.

## 2. Màu (token ngữ nghĩa)
Tương phản **tính bằng script** (chữ ≥ 4.5:1, thành phần UI ≥ 3:1). Ba dòng chữ đầu: mức thấp nhất trên cả sáu nền; các dòng còn lại: trên `--bg`, `--surface`, `--soft`.

| Token | Sáng | Tối | Dùng cho | Thấp nhất (sáng / tối) |
|---|---|---|---|---|
| `--bg` / `--surface` / `--soft` / `--tint` | `#f8f7f5` / `#ffffff` / `#f2f4f8` / `#dfe9ff` | `#0b1020` / `#131a2e` / `#1d2640` / `#22305f` | nền trang / thẻ / nền phụ / mục đang chọn, thẻ chủ đề | — |
| `--mine` / `--theirs` | `#d8e6ff` / `#f1f2f5` | `#243a78` / `#1f2842` | bong bóng của mình / của người khác | — |
| `--text` | `#071333` | `#e8ecf8` | chữ chính | 14.51 / 9.11 |
| `--text-muted` | `#4b5972` | `#a8b2cb` | chữ phụ | 5.61 / 5.07 |
| `--primary` | `#0038e5` | `#a3b8ff` | hành động, link, focus | 6.19 / 5.56 |
| `--danger` | `#b0222d` | `#ff9b91` | lỗi | 6.13 / 7.37 |
| `--success` | `#16734b` | `#79d794` | thành công | 5.32 / 8.52 |
| `--border-strong` | `#7b869b` | `#73809f` | viền ô nhập (cần ≥ 3:1) | 3.33 / 3.79 |

Lấy từ `design-tokens.css` của kit; ba màu chữ phụ, lỗi, viền ô nhập được làm đậm hơn để đạt AA trên mọi nền. Kit không có giao diện tối nên bảng tối là của dự án.

**Hero:** mảng `#001A80` cắt chéo, chữ trắng (14.39:1); có test Playwright đo từng điểm ảnh phía sau chữ ở bốn cỡ màn hình. `--border` chỉ để trang trí. Sáu tông `tone-0..5` cho chữ tắt tên: gán theo id, chữ trắng ≥ 5.34; tên luôn có bằng chữ.

## 3. Chữ
- **Inter** cho toàn bộ giao diện, tiêu đề dùng nét đậm (700). SIL OFL 1.1, đủ ký tự tiếng Việt, đóng gói cùng ứng dụng (không gọi CDN); giấy phép ở `web/public/licenses/`. Thay bằng font thương hiệu khi có tài liệu.
- **Tiếng Việt:** line-height thân bài tối thiểu 1.5 để dấu không bị chạm dòng; phải kiểm thử hiển thị đủ dấu (ví dụ "ệ", "ữ", "ặ") trên font cuối cùng.
- Thang: `12 / 14 / 16 / 18 / 20 / 24 / 30 / 36` px; thân bài 16 px; heading dùng token `--text`.
- Độ rộng dòng đọc 60–75 ký tự cho Q&A/forum.

## 4. Khoảng cách, hình khối, độ nổi
- Thang spacing 4 px: `4 8 12 16 24 32 48 64`.
- Bo góc: `8` (nút, ô nhập, mục menu), `12` (thẻ, khung), `14` (bong bóng chat), tròn (ảnh đại diện, số đếm). Thẻ dùng viền mảnh, không đổ bóng.
- Thanh trên: logo, Tổng quan / Cộng đồng / Tin nhắn, tìm kiếm, chuông, tài khoản. Trong một cộng đồng có thêm thanh phụ (Hỏi & Đáp, Diễn đàn, Trò chuyện, Kiểm duyệt). Dưới `lg` cả hai gộp vào menu trượt.
- Hỏi & Đáp, Diễn đàn: hai khung cuộn riêng. Trò chuyện: ba khung từ `xl`; khung thông tin bên phải ẩn/hiện được, dưới `xl` thì đè lên. Mobile hiện từng màn.
- Khối dùng chung ở `components/ui/kit.tsx`; thẻ cộng đồng `GroupCard`, ô soạn bài `Composer`, ô Markdown `Editor`, thanh thích/sao chép `PostActions`.

### Tài sản hình ảnh (`web/src/assets/`)
- Nguồn: UI kit của người dùng. Ảnh hero, ảnh bìa và 24 ảnh đại diện là hình tạo bằng AI theo ghi chú của kit; cần người phụ trách thương hiệu xem trước khi dùng công khai (nhất là logo trên áo trong ảnh hero).
- Logo là file gốc đã cắt lề và thu nhỏ, không vẽ lại: bản xanh cho nền sáng, bản trắng cho nền tối.
- Ảnh bìa chọn theo từ khóa trong tên cộng đồng (`lib/covers.ts`), không khớp thì cố định theo id. Chỉ để trang trí.

### Phần của mẫu chưa làm vì chưa có dữ liệu thật
| Trong mẫu | Hiện tại | Cần gì |
|---|---|---|
| Level, XP | thay bằng số câu hỏi, thảo luận, trả lời | LMS cung cấp điểm và cấp độ |
| Số thành viên, chồng ảnh thành viên | loại cộng đồng và vai trò | thêm trường vào API cộng đồng |
| Upcoming events | không hiện | bảng và API sự kiện |
| Our experts | "Thành viên tích cực" (số liệu thật 30 ngày) | API danh sách người có vai trò chuyên gia |
| Lưu ảnh đại diện | chỉ trên trình duyệt đang dùng, có ghi rõ | cột ảnh đại diện và API cập nhật |
| Đổi tóc, mắt, trang phục | không làm | bộ ảnh tách lớp; ảnh của kit là hình phẳng |
| Tin nhắn riêng, tab All/Direct/Groups | không hiện | chưa thuộc phạm vi đã duyệt |
| Explore, My Learning, Events trên thanh trên | không hiện | địa chỉ các trang tương ứng trên LMS |

## 5. Layout
Khung: thanh trên + thanh phụ theo cộng đồng + `main` (xem `WIREFRAMES.md`). Breakpoint `sm 640 · md 768 · lg 1024 · xl 1280` (đề xuất; Zulip dùng biến breakpoint tương tự — Source-verified ở mức CSS).

## 6. Thành phần và trạng thái bắt buộc

| Nhóm | Thành phần | Trạng thái phải có |
|---|---|---|
| Form | Input, Textarea, Select, Tag picker, Markdown editor (soạn/xem trước), Checkbox, Radio | default, hover, focus, disabled, error (có chữ, không chỉ màu), nhãn truy cập |
| Điều hướng | Sidebar community, Tab, Breadcrumb, Pagination ("Tải thêm" cursor), Menu avatar | active, focus, collapsed |
| Nội dung | Question card, Post, Comment, Vote control, Tag, Badge (accepted, official, pending), Avatar nội bộ | loading skeleton, rỗng, lỗi, đã xóa/ẩn |
| Chat (P4) | Message, Composer, Reaction, Dải unread, Presence dot, Dải "kết nối lại" | gửi, đang gửi, lỗi gửi, đã sửa |
| Phản hồi | Toast, Dialog xác nhận, Banner lỗi, Empty state, Skeleton, Spinner có nhãn | `role="status"`/`alert` đúng loại |
| Kiểm duyệt | Review item, Snapshot viewer, Lý do hành động | đang xử lý, hoàn tất |

## 7. Khả năng truy cập
- Mọi trang có landmark `main`; input luôn có `label` (bài học từ Answer: thiếu `main`, textbox không tên — Observed).
- Focus ring `2px --primary` offset `2px`; không `outline: none` mà không thay thế.
- Mục tiêu chạm ≥ 44×44 px trên mobile; hỗ trợ `prefers-reduced-motion` và `prefers-color-scheme`.
- Nội dung người dùng (Markdown) được render trong vùng có kiểu riêng, không phá heading outline của trang.
- Không dùng màu làm tín hiệu duy nhất (✔ kèm chữ "Đã chấp nhận").

## 8. Kỹ thuật triển khai (liên quan đến stack đã định)
- **Tailwind CSS**: token là CSS variables, ánh xạ vào `theme.extend.colors` (`primary`, `surface`, `muted`…); không dùng màu hex rải rác.
- **shadcn/ui** (nếu giữ): phù hợp vì dựa trên primitive có hỗ trợ a11y; **sao chép component vào repo** nên cần rà giấy phép và audit dependency; không coi là đã đạt WCAG chỉ vì dùng thư viện — vẫn phải kiểm thử.
- Markdown render: HTML đã sanitize từ server (FS-SEC-02); client không `dangerouslySetInnerHTML` với dữ liệu chưa sanitize.
- Icon: bộ icon nội bộ/SVG đóng gói, không tải từ CDN ngoài (quyền riêng tư).
- i18n: `vi` mặc định, `en` dự phòng; không nhúng chuỗi trong component.

## 9. Điều chưa xác minh / việc tiếp theo
1. Brand guideline TÜV NORD và CSS LMS (màu, font, logo, khoảng trống an toàn).
2. Đo tương phản cho các token còn lại; audit WCAG trên UI thực.
3. Font thương hiệu chính thức (nếu có) và giấy phép web font của nó.
4. Ngôn ngữ: giao diện giữ tiếng Việt; mẫu của kit dùng tiếng Anh.
