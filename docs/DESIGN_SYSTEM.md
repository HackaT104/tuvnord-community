# DESIGN SYSTEM — TÜV NORD Learning Community

Phiên bản: 0.4-draft · **Proposed.** ⚠ Chưa có brand guideline chính thức (giả định A5). Màu gốc `#001FD2` **lấy mẫu từ logo TÜV NORD** trong hai file độc lập của người dùng (logo PNG của bộ dựng SCORM và ảnh logo trong mẫu Word Annex RP); không phải giá trị do TÜV NORD công bố. Bố cục theo ảnh mẫu thứ ba (thanh bên kính mờ, danh sách và chi tiết) và thứ tư (ô soạn bài, thẻ bài viết) người dùng gửi, không dùng logo hay ảnh của mẫu.

## 1. Nguyên tắc
Chuyên nghiệp, sạch, học thuật, doanh nghiệp, đồng nhất với LMS, dễ truy cập (WCAG 2.2 AA là mục tiêu). Mật độ nội dung vừa phải: đọc dài (Q&A, forum) thoáng, chat gọn hơn.

## 2. Màu (token ngữ nghĩa)
Tương phản **tính bằng script** (chữ ≥ 4.5:1, thành phần UI ≥ 3:1). Giá trị là mức thấp nhất trên `--bg`, `--surface`, `--soft`, `--tint`.

| Token | Sáng | Tối | Dùng cho | Thấp nhất (sáng / tối) |
|---|---|---|---|---|
| `--bg` / `--surface` / `--soft` / `--tint` | `#fafbfc` / `#ffffff` / `#f1f3f8` / `#e8ecff` | `#0e1220` / `#151a2b` / `#1f263b` / `#232d5c` | khung chi tiết / danh sách, thẻ / dòng đang chọn, ô nhập / thẻ chủ đề | — |
| `--text` | `#161b2c` | `#e8ebf5` | chữ chính | 14.56 / 11.01 |
| `--text-muted` | `#5b6479` | `#a5adc4` | chữ phụ | 5.04 / 5.85 |
| `--primary` | `#001fd2` | `#a3b2ff` | hành động, link, focus | 8.40 / 6.48 |
| `--danger` | `#b42318` | `#ff9b91` | lỗi | 5.60 / 6.46 |
| `--success` | `#1c7433` | `#79d794` | thành công | 4.97 / 7.47 |
| `--border-strong` | `#7f879d` | `#6f7a9a` | viền input | 3.23 / 3.52 (trên bg/surface/soft) |
| `--mine` | `#001fd2` | `#3347e6` | bong bóng của mình | chữ trắng 9.87 / 6.59 |

**Nền thanh bên `.aurora`:** các mảng xanh TÜV NORD nhòe vào nhau, vẽ bằng CSS (không dùng ảnh). Chữ trắng ≥ 4.5:1 ở mọi điểm ảnh, kể cả mục đang chọn; có test Playwright đo từng điểm ảnh. Số thông báo dùng nền `#C8F751`, chữ `#161B2C`.

`--border` chỉ để trang trí (thẻ đã tách bằng nền và bóng), không mang thông tin. Sáu tông nhận diện `tone-0..5` cho avatar: chữ trắng trên tông đậm ≥ 5.34. Màu gán theo id, chỉ trang trí; tên luôn có bằng chữ.

## 3. Chữ
- Tiêu đề: **Source Serif 4**; phần còn lại: **Inter**. Cả hai là SIL OFL 1.1, có bộ ký tự tiếng Việt, đóng gói cùng ứng dụng (không gọi CDN); giấy phép nằm ở `web/public/licenses/`. Thay bằng font thương hiệu khi có tài liệu.
- **Tiếng Việt:** line-height thân bài tối thiểu 1.5 để dấu không bị chạm dòng; phải kiểm thử hiển thị đủ dấu (ví dụ "ệ", "ữ", "ặ") trên font cuối cùng.
- Thang: `12 / 14 / 16 / 18 / 20 / 24 / 30 / 36` px; thân bài 16 px; heading dùng token `--text`.
- Độ rộng dòng đọc 60–75 ký tự cho Q&A/forum.

## 4. Khoảng cách, hình khối, độ nổi
- Thang spacing 4 px: `4 8 12 16 24 32 48 64`.
- Bo góc: `11` (avatar), `12` (nút, select, mục menu), `16` (thẻ, bong bóng, ô nội dung), `28` (tấm nội dung đè lên thanh bên), `999` (ô nhập một dòng, thẻ chủ đề, số đếm).
- Một mức bóng mảnh `--shadow` cho thẻ.
- Thanh bên `280px` (lớp phủ < `lg`), chứa logo, chuông, tìm kiếm, menu, tài khoản; không có thanh trên ở desktop.
- Hỏi & Đáp, Diễn đàn, Trò chuyện: danh sách `336px` (`384px` từ `xl`) + chi tiết, hai khung cuộn riêng; mobile hiện từng màn. Mở bài không làm mất vị trí cuộn và bộ lọc của danh sách.
- Trang chủ: bảng tin + cột tổng quan `304px` từ `xl`.
- Khối dùng chung ở `components/ui/kit.tsx`; ô soạn bài `Composer`, ô Markdown `Editor`, thanh thích/sao chép `PostActions`.

## 5. Layout
Khung: banner + sidebar ngữ cảnh + `main` (xem `WIREFRAMES.md`). Breakpoint `sm 640 · md 768 · lg 1024 · xl 1280` (đề xuất; Zulip dùng biến breakpoint tương tự — Source-verified ở mức CSS).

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
- Focus ring `2px --primary` offset `2px` (tương phản 8.00); không `outline: none` mà không thay thế.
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
4. Bản mockup độ trung thực cao (hiện chỉ có wireframe thấp).
