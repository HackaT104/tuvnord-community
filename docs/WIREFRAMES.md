# WIREFRAMES & LAYOUT — TÜV NORD Learning Community

Phiên bản: 0.1-draft · **Low-fidelity, Proposed.** Chưa có ảnh chụp LMS nên chưa đối chiếu nhận diện thị giác (giả định A5). Hình dưới chỉ mô tả **bố cục và hành vi**, không phải thiết kế hoàn thiện, và không sao chép giao diện của bất kỳ sản phẩm tham chiếu nào.

Cơ sở UX (đều lấy từ nghiên cứu, kèm nhãn):
- Sidebar ngữ cảnh + vùng nội dung: Zulip `left_sidebar` (Source-verified), Discourse (Inferred từ route).
- Câu hỏi: chi tiết gọi 7 API song song, sort `newest/active/hot/score/unanswered` (Answer, Runtime-verified/Source-verified).
- Trạng thái rỗng/tải/lỗi có thành phần riêng (Answer, Observed).
- **Tránh:** Answer thiếu landmark `main` và có ô soạn không tên (Observed) → mọi trang phải có `main`, mọi input có nhãn.

Breakpoint đề xuất: `sm 640 · md 768 · lg 1024 · xl 1280`. Dưới `lg`, sidebar thành overlay (mẫu Zulip, Source-verified ở mức CSS).

## 1. Khung ứng dụng (desktop ≥ lg)

```
┌──────────────────────────────────────────────────────────────────────────┐
│ [≡] TÜV NORD Learning Community   [ Tìm kiếm…  / ]        🔔(3)  [Avatar▾]│  banner
├───────────────┬──────────────────────────────────────────────────────────┤
│ COMMUNITY CỦA │  <main>                                                   │
│ TÔI           │                                                           │
│ ▸ ISO 27001   │   (nội dung trang)                                        │
│ ▸ Công ty ABC │                                                           │
│ ▸ Toàn hệ     │                                                           │
│   thống       │                                                           │
│ ───────────── │                                                           │
│ ISO 27001     │                                                           │
│  Hỏi & Đáp    │                                                           │
│  Diễn đàn     │                                                           │
│  Chat (P4)    │                                                           │
│  Tri thức     │                                                           │
│  Chuyên gia   │                                                           │
│  Quản trị*    │   (* chỉ admin/mod)                                       │
└───────────────┴──────────────────────────────────────────────────────────┘
```
Landmarks: `banner`, `navigation` (sidebar), `main`, `contentinfo`. Phím `/` focus ô tìm kiếm.

## 2. Community Home

```
┌──────────────────────────────────────────────────────────┐
│ Xin chào, {tên}                                          │
│ ┌ Cần bạn trả lời ─────────────┐ ┌ Hoạt động gần đây ───┐│
│ │ • Câu hỏi chờ chuyên gia (2) │ │ • A trả lời câu hỏi … ││
│ │ • Câu hỏi chưa có trả lời (5)│ │ • B đăng topic …      ││
│ └──────────────────────────────┘ └───────────────────────┘│
│ Community của tôi                                         │
│ [ISO 27001  · 120 thành viên]  [Công ty ABC · 40]         │
│ Câu hỏi nổi bật tuần này  ▸ xem tất cả                    │
└──────────────────────────────────────────────────────────┘
```
Rỗng: "Bạn chưa tham gia community nào. Ghi danh một khóa trên LMS để bắt đầu." + nút "Mở LMS".

## 3. Danh sách câu hỏi

```
┌ Hỏi & Đáp · ISO 27001 ──────────────────── [ + Đặt câu hỏi ] ┐
│ Sắp xếp: [Mới nhất][Hoạt động][Nổi bật][Chưa trả lời]  Tag: ▾ │
│ ┌──────────────────────────────────────────────────────────┐ │
│ │ ▲ 12   ✔ 3  Tiêu đề câu hỏi …                            │ │
│ │ ▼        trả lời   #iso27001 #audit   · Nguyễn A · 2 giờ │ │
│ └──────────────────────────────────────────────────────────┘ │
│  (… cursor pagination: "Tải thêm")                            │
└──────────────────────────────────────────────────────────────┘
```
Trạng thái: loading = skeleton 5 dòng; rỗng = "Chưa có câu hỏi" + CTA; lỗi = "Không tải được" + "Thử lại". Badge: ✔ accepted, "Chờ chuyên gia", "Đã đóng — trùng lặp".

## 4. Chi tiết câu hỏi

```
┌ Tiêu đề câu hỏi                                   [Theo dõi][⚑ Báo cáo] ┐
│ ▲ 12 ▼  Nội dung Markdown…                                              │
│         #iso27001 #audit                          Nguyễn A · 2 giờ trước │
│         💬 Bình luận (2)   [Thêm bình luận]                              │
│ ─── 3 câu trả lời ───────────────────── Sắp xếp: [Điểm][Mới nhất] ────── │
│ ✔ Câu trả lời được chấp nhận                  🏷 Giảng viên (chính thức) │
│ ▲ 9 ▼  Nội dung…                                                         │
│ ▲ 2 ▼  Nội dung…                              [Chấp nhận] (tác giả/mod)  │
│ ─── Câu trả lời của bạn ───────────────────────────────────────────────  │
│ [ Soạn Markdown │ Xem trước ]                              [ Gửi ]       │
│ Câu hỏi liên quan: …                                                     │
└─────────────────────────────────────────────────────────────────────────┘
```
Soạn: ô có nhãn truy cập, đếm ký tự, tự lưu nháp. Bị silence: thay ô soạn bằng thông báo và thời điểm hết hạn.

## 5. Đặt câu hỏi

```
┌ Đặt câu hỏi ───────────────────────────────────────────────────────┐
│ Tiêu đề *  [____________________________________] (6–150)          │
│  ⓘ Câu hỏi tương tự:  • …  • …                                      │
│ Nội dung * [ Soạn │ Xem trước ]                                      │
│ Tag *      [chọn từ danh sách…]                                      │
│ ☐ Gửi tới chuyên gia (theo tag)                                      │
│ Nháp đã lưu 12:03                         [Hủy]  [Đăng câu hỏi]      │
└─────────────────────────────────────────────────────────────────────┘
```
Pre-mod bật: thông báo sau khi gửi "Câu hỏi đang chờ duyệt".

## 6. Diễn đàn (category → topic)

```
Category list:  [Khóa học ▸ ISO 27001]  [Thông báo]  [Chia sẻ kinh nghiệm]
Topic list:     📌 Quy định community      (closed 🔒)
                   Chủ đề thảo luận …   12 trả lời · hoạt động 1 giờ
Topic view:     #1 Bài mở đầu
                #2 Trả lời  ↳ trả lời #1  [♥ 3] [🔖] [⚑]
                (post phẳng, hiển thị "trả lời #n"; nested = Defer)
```

## 7. Chat nhóm (P4) — desktop

```
┌ Channels ────┬ #chuong-3 ▸ Topic: Câu hỏi bài tập 2        ● 12 online ┐
│ ● ISO 27001  │ Topics (chưa đọc ở trên)    │ 10:02 A: …               │
│   # chung    │  • Bài tập 2           (3)  │ 10:03 B: @A xem mục 4    │
│   # chuong-3 │  • Tài liệu tham khảo       │ ── tin chưa đọc ──        │
│ ○ Công ty ABC│                              │ 10:15 C: …    [😀 2]     │
│              │                              ├──────────────────────────┤
│              │                              │ [Soạn tin…        ] [Gửi]│
└──────────────┴──────────────────────────────┴──────────────────────────┘
```
Mobile (< lg): màn 1 = danh sách channel; màn 2 = danh sách topic; màn 3 = hội thoại. Dải "Đang kết nối lại…" khi offline. Số chưa đọc tính theo topic (cursor), tắt tiếng không cộng vào badge tổng.

## 8. Hàng đợi kiểm duyệt (mod)

```
┌ Kiểm duyệt ───────────────────  Lọc: [Chờ duyệt][Bị báo cáo][Chỉnh sửa] ┐
│ ⚑ Bài của X (2 báo cáo, lý do: spam)   Snapshot lúc báo cáo ▾            │
│    [Bỏ qua] [Gỡ bài] [Silence ▾] [Xem ngữ cảnh]                          │
│ ⏳ Câu hỏi chờ duyệt (user mới)         [Duyệt] [Từ chối ▾]               │
└─────────────────────────────────────────────────────────────────────────┘
```
Mỗi hành động yêu cầu lý do (ghi vào modlog).

## 9. Thông báo

```
🔔  [Tất cả][Chưa đọc]        [Đánh dấu tất cả đã đọc]
  • A đã trả lời câu hỏi của bạn "…"            2 phút
  • Câu trả lời của bạn được chấp nhận ✔        1 giờ
  • Bạn được nhắc trong "…"                      hôm qua
```
Rỗng: "Không có thông báo mới."

## 10. Responsive & a11y checklist (áp dụng cho mọi màn)

- Có `main`; thứ tự heading hợp lý; mọi input/nút icon có nhãn truy cập.
- Điều hướng bằng bàn phím đầy đủ; focus rõ ràng; phím tắt cơ bản (`/`, `c`, `j/k`) — bộ đầy đủ kiểu Zulip là **Defer**.
- Không chỉ dùng màu để truyền thông tin; hỗ trợ `prefers-reduced-motion`.
- Cần audit WCAG riêng sau khi có UI (chưa thể kết luận từ wireframe).
