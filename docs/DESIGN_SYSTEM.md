# DESIGN SYSTEM — TÜV NORD Learning Community

Phiên bản: 0.5-draft · **Proposed.** Theo UI kit và ảnh mẫu người dùng gửi (trang chủ, Messages, Avatar Studio). Kit tự ghi rõ các giá trị của nó là tham chiếu gần đúng, **không phải brand guideline chính thức**.

## 1. Nguyên tắc
Chuyên nghiệp, sạch, học thuật, doanh nghiệp, đồng nhất với LMS, dễ truy cập (WCAG 2.2 AA là mục tiêu). Mật độ nội dung vừa phải: đọc dài (Q&A, forum) thoáng, chat gọn hơn.

## 2. Màu (token ngữ nghĩa)
Tương phản **tính bằng script** (chữ ≥ 4.5:1, thành phần UI ≥ 3:1). Ba dòng chữ đầu: mức thấp nhất trên cả sáu nền; các dòng còn lại: trên `--bg`, `--surface`, `--soft`.

| Token | Sáng | Dùng cho | Thấp nhất |
|---|---|---|---|
| `--bg` / `--surface` / `--soft` / `--tint` | `#f8f7f5` / `#ffffff` / `#f2f4f8` / `#dfe9ff` | nền trang / thẻ / nền phụ / mục đang chọn, thẻ chủ đề | — |
| `--mine` / `--theirs` | `#d8e6ff` / `#f1f2f5` | bong bóng của mình / của người khác | — |
| `--text` | `#071333` | chữ chính | 14.51 |
| `--text-muted` | `#4b5972` | chữ phụ | 5.61 |
| `--primary` | `#001fd2` | hành động, link, focus; bằng màu của LMS | 7.84 |
| `--danger` | `#b0222d` | lỗi | 6.13 |
| `--success` | `#16734b` | thành công | 5.32 |
| `--border-strong` | `#7b869b` | viền ô nhập (cần ≥ 3:1) | 3.33 |

Lấy từ `design-tokens.css` của kit; ba màu chữ phụ, lỗi, viền ô nhập được làm đậm hơn để đạt AA trên mọi nền.

**Thanh điều hướng:** thanh kính nổi bo tròn theo LMS (`.glass`, nền trắng 84%); trang chủ đặt đè lên ảnh, trang khác nằm trên nội dung. Độ mờ không hạ dưới 82%: chữ phụ phải ≥ 4.5:1 cả khi phía sau là màu đen.

**Hero:** mảng `#001A80` (cắt chéo từ `lg`), chữ trắng (14.39:1); có test Playwright đo từng điểm ảnh phía sau chữ ở bốn cỡ màn hình. `--border` chỉ để trang trí. Sáu tông `tone-0..5` cho chữ tắt tên: gán theo id, chữ trắng ≥ 5.34; tên luôn có bằng chữ.

## 3. Chữ
- **Inter** cho toàn bộ giao diện, tiêu đề dùng nét đậm (700). SIL OFL 1.1, đủ ký tự tiếng Việt, đóng gói cùng ứng dụng (không gọi CDN); giấy phép ở `web/public/licenses/`. Thay bằng font thương hiệu khi có tài liệu.
- **Tiếng Việt:** line-height thân bài tối thiểu 1.5 để dấu không bị chạm dòng; phải kiểm thử hiển thị đủ dấu (ví dụ "ệ", "ữ", "ặ") trên font cuối cùng.
- Thang: `12 / 14 / 16 / 18 / 20 / 24 / 30 / 36` px; thân bài 16 px; heading dùng token `--text`.
- Độ rộng dòng đọc 60–75 ký tự cho Q&A/forum.

## 4. Khoảng cách, hình khối, độ nổi
- Thang spacing 4 px: `4 8 12 16 24 32 48 64`.
- Bo góc: `8` (nút, ô nhập, mục menu), `12` (thẻ, khung), `14` (bong bóng chat), tròn (ảnh đại diện, số đếm). Thẻ dùng viền mảnh, không đổ bóng.
- **Thanh trên trùng kích thước với LMS** (số đo do chủ dự án gửi 12/2026; `.topbar` trong `index.css`): rộng tối đa 1344, lề `clamp(12,3vw,32)`, cách mép trên `clamp(12,1.6vw,24)`, cao 64, bo 20; dưới 640 px cao 58, bo 16. Logo 150, chữ cạnh logo 14/20 nét 500, mục 13/19,5 nét 500 cách nhau 24, ô tìm 190×34 chữ 13, ảnh 32, tên 14, vai trò 11. Cuộn quá 24 px thì cách mép 8, cao 56, bo 16. Nội dung bên dưới đứng yên khi thanh thu lại. Đổi thì phải đổi cả hai bên; có test đo ở sáu cỡ màn hình. Màn hình cảm ứng: ô tìm cao 44.
- Thanh trên, cùng mục và thứ tự với LMS (`lib/lms.ts`): hình ngôi nhà (Trang chủ), Về chúng tôi, Khóa học, Cộng đồng, Thư viện; rồi tìm kiếm, phong thư (Tin nhắn), chuông, tài khoản. "Cộng đồng" luôn là mục đang chọn. Các mục hiện từ `xl`; dưới đó nằm trong ngăn "Menu". Dưới 640 px "Learning Community" xuống dưới logo; dưới 360 px thì ẩn.
- **Trang cộng đồng** (`/groups`, `/c/*`, `/q/*`, `/t/*`): thanh phụ có trái là "Cộng đồng của tôi" rộng đúng bằng cột trái (`columnCls`: 272 px, từ `xl` 320 px), phải là tên cộng đồng đang mở và Hỏi & Đáp, Diễn đàn, Trò chuyện, Kiểm duyệt (theo quyền). Cột trái là danh sách cộng đồng; dưới `lg` nó thành ngăn trượt mở từ nút "Cộng đồng của tôi". Phòng trò chuyện giữ cột kênh của mình nên ở mọi cỡ màn hình đều dùng nút này.
- **Tin mới của một cộng đồng:** tên in đậm, chuông (thông báo) hoặc phong thư (tin nhắn), kèm chữ cho trình đọc màn hình (`NewMark`). Không dùng màu làm dấu hiệu duy nhất.
- **Phong thư** (`Inbox`): mở danh sách mọi cuộc trò chuyện còn tin chưa đọc ở mọi cộng đồng (tên chủ đề, cộng đồng, kênh, tin cuối, số tin), rồi vài cuộc gần đây; bấm một dòng thì tới vạch "Tin chưa đọc". Ở màn hình nhỏ, mục "Tin nhắn" trong menu mở `/messages` với cùng danh sách. Tổng số trong danh sách bằng số trên phong thư (cùng bỏ kênh, chủ đề đã tắt tiếng).
- **Quay về danh sách** (`ReturnLink`, `lib/trail.ts`): trang ngay trước là danh sách của đúng cộng đồng thì lùi một bước lịch sử như nút Back; đến từ nơi khác thì mở danh sách ở đầu trang. Địa chỉ trang trước ghi trong `history.state`. `Shell` tự nhớ vị trí cuộn theo từng mục lịch sử ở cả hai kiểu cuộn, và đưa tiêu điểm về liên kết vừa bấm.
- **Tổng quan:** ảnh đầu trang cao `clamp(256, 17.5vw, 336)` từ `lg`; dưới đó ảnh hiện trọn người, không đè lên chữ. "Cộng đồng của tôi" là hàng thẻ 248 px trượt ngang (`CommunityRow`). Mục tiêu: 1440×900 thấy cả hàng này và phần đầu ô soạn bài, "Đang sôi nổi"; có test.
- Trò chuyện: ba khung từ `xl`; khung thông tin bên phải ẩn/hiện được, dưới `xl` thì đè lên. Mobile hiện từng màn.
- Khối dùng chung ở `components/ui/kit.tsx`; thẻ cộng đồng `GroupCard`, ô soạn bài `Composer`, ô Markdown `Editor`, thanh thích/sao chép `PostActions`.

### Chân trang
- Giống LMS: `components/footer.css` là CSS của LMS giữ nguyên, phần chỉnh riêng nằm ở cuối tệp. LMS đổi thì chép lại và chạy `e2e/footer.spec.ts`.
- Là phần cuối của khung cuộn (cạnh `<main>`, không nằm trong `<main>` để vẫn là landmark `contentinfo`). Không có ở phòng trò chuyện và `/messages`.
- Trang cộng đồng từ `lg`: cột trái đứng yên và cuộn riêng; nội dung bên phải cuộn theo trang. Mở một bài rồi quay lại thì danh sách, bộ lọc và vị trí cuộn còn nguyên.

### Tài sản hình ảnh (`web/src/assets/`)
- Nguồn: UI kit của người dùng. Ảnh hero, ảnh bìa và 24 ảnh đại diện là hình tạo bằng AI theo ghi chú của kit; cần người phụ trách thương hiệu xem trước khi dùng công khai (nhất là logo trên áo trong ảnh hero).
- `favicon.ico`, `icon.png` trong `web/public/` là đúng hai tệp của LMS; LMS đổi thì chép lại.
- Logo là file gốc đã cắt lề và thu nhỏ, không vẽ lại: luôn dùng bản xanh vì giao diện luôn sáng.
- Ảnh bìa khóa học lấy từ LMS (`cover_url`, ADR-030): khung luôn 16:9, `object-contain`, không cắt vì chữ và logo nằm trong ảnh. Khóa chưa có ảnh và cộng đồng chung dùng ảnh minh họa, chọn theo từ khóa trong tên (`lib/covers.ts`).

### Phần của mẫu chưa làm vì chưa có dữ liệu thật
| Trong mẫu | Hiện tại | Cần gì |
|---|---|---|
| Level, XP | thay bằng số câu hỏi, thảo luận, trả lời | LMS cung cấp điểm và cấp độ |
| Chồng ảnh thành viên | số thành viên thật, không có ảnh | API danh sách thành viên |
| Upcoming events | không hiện | bảng và API sự kiện |
| Our experts | "Thành viên tích cực" (số liệu thật 30 ngày) | API danh sách người có vai trò chuyên gia |
| Đổi tóc, mắt, trang phục | không làm | bộ ảnh tách lớp; ảnh của kit là hình phẳng |
| Tin nhắn riêng, tab All/Direct/Groups | không hiện | chưa thuộc phạm vi đã duyệt |
| Explore, Events trên thanh trên | không hiện | thanh trên theo đúng menu của LMS |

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
- Mục tiêu chạm ≥ 44×44 px trên mobile; hỗ trợ `prefers-reduced-motion`. Giao diện luôn sáng, không theo `prefers-color-scheme` (chủ dự án quyết định 12/2026).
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
