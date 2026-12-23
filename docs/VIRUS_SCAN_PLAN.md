# Quét virus tệp đính kèm — số đo và phương án (D11)

Trạng thái: **đề xuất, chờ duyệt.** Chưa viết mã.

## 1. Phạm vi
Chỉ cần quét **PDF**. Ảnh đã được giải mã rồi mã hóa lại, nên dữ liệu gốc không còn tới tay người tải về.

## 2. Số đo
Container 4 nhân/16 GB (nhanh hơn VPS). ClamAV 1.5.5 của Ubuntu 24.04. Bộ mẫu lấy từ ảnh Docker chính thức `clamav/clamav:stable`, chữ ký hợp lệ: main 63, daily 28210 (13/12/2026), bytecode 339; khoảng 3,6 triệu mẫu, 108 MB trên đĩa. Mỗi số đo một tới hai lần.

| Cách chạy | RAM lúc rảnh | RAM đỉnh | Thời gian |
|---|---|---|---|
| **A. Theo đợt** (`clamscan`, chỉ chạy khi có tệp) | 0 | 0,97–1,03 GB, trong 8–12 giây | 7,9 giây cho 1 tệp, 12 giây cho 9 tệp; 1 nhân CPU |
| **B. Thường trực** (`clamd`), ngừng quét khi nạp mẫu | 1,0 GB | 1,0 GB | 0,01–1,7 giây/tệp; mỗi lần cập nhật mẫu ngừng quét 37 giây |
| **C. Thường trực**, vẫn quét khi nạp mẫu | 1,0 GB, thành 1,9 GB sau lần nạp mẫu đầu | 1,9 GB | như B, không ngừng |

Gần như toàn bộ thời gian của cách A là nạp bộ mẫu.

| Tệp thử | Kết quả | clamd |
|---|---|---|
| PDF chữ, PDF ảnh quét 5 MB, PDF xuất từ Chromium | sạch | 0,3–0,9 giây |
| PDF chứa chuỗi thử EICAR trong tệp nhúng đã nén | **phát hiện** | 13 ms |
| Bom nén 4 MB → 4,5 GB | **bị chặn** (vượt giới hạn giải nén) | 1,7 giây |
| 48.000 stream nhỏ, 4,9 MB | sạch | 0,8 giây |
| PDF cần mật khẩu để mở | **bị chặn** khi bật `alert-encrypted-doc` | — |
| PDF chỉ khóa sửa | sạch | — |

EICAR chỉ chứng minh đường quét hoạt động, **không** đo được tỷ lệ phát hiện virus thật.

## 3. Ngân sách RAM trên VPS (3,8 GB, dùng chung LMS)
Hệ thống và LMS dùng khoảng 0,8 GB (Phase 0); trần dự kiến của `community-api` 0,5 GB và `community-db` 0,75 GB. Còn khoảng **1,7 GB**.

- A: còn khoảng 0,7 GB trong vài giây mỗi đợt, bình thường còn nguyên. **Vừa, nhưng sát** ngưỡng cảnh báo 800 MB.
- B: mất thường xuyên 1 GB, còn khoảng 0,7 GB cho mọi thứ khác. Không khuyến nghị.
- C: vượt quá RAM. Loại.

## 4. Đề xuất: cách A, quét theo đợt
1. **Tải lên:** PDF được nhận và gắn vào bài như hiện nay, trạng thái "chờ quét". Không ai tải về được, kể cả tác giả, cho tới khi sạch. Giao diện ghi "Đang kiểm tra an toàn".
2. **Quét:** dịch vụ riêng `community-scan`, 15 giây xem một lần; có tệp chờ thì chạy `clamscan` một lượt cho tất cả. Dự kiến chờ dưới 1 phút (15 giây đợi + 8–12 giây quét, VPS chậm hơn nên phải đo lại ở staging).
3. **Kết quả:** sạch ⇒ mở tải về. Có virus ⇒ xóa tệp, giữ mã băm và tên mẫu, báo tác giả và người quản trị. Có mật khẩu hoặc vượt giới hạn ⇒ từ chối, nói rõ lý do.
4. **Quét lỗi thì đóng, không mở:** tệp ở lại "chờ quét", ghi log ERROR. Bộ mẫu cũ quá 7 ngày cũng cảnh báo.
5. **Quét lại** ban đêm các PDF của 30 ngày gần nhất, vì virus mới thường có mẫu sau vài ngày.
6. **Cô lập:** unit systemd riêng, không mạng, chỉ đọc thư mục tệp, `MemoryMax=1300M`, `Nice=19`, một tiến trình tại một thời điểm. Không chạy bên trong `community-api`, vì trần 512 MB của nó sẽ làm việc quét bị dừng.
7. **Cập nhật mẫu:** `freshclam` mỗi ngày một lần vào ban đêm, dùng chung khóa với việc quét: nó nạp thử bộ mẫu mới nên cũng cần khoảng 1 GB.

Phần gọi trình quét tách sau một giao diện nhỏ, để đổi sang `clamd` khi VPS có 8 GB mà không sửa phần còn lại.

**Đã cân nhắc và loại:** dịch vụ quét bên ngoài (tệp của học viên rời khỏi hệ thống); không nhận PDF (mất tính năng, nhưng là đường lùi nếu VPS không đủ RAM); máy riêng chỉ để quét (tốt hơn về cô lập, tốn thêm chi phí).

**Giấy phép:** ClamAV là GPL-2.0. Community gọi nó như một chương trình riêng, không liên kết hay sao chép mã.

## 5. Giới hạn còn lại
- Không bắt được virus quá mới, và không chặn đường dẫn lừa đảo trong PDF. Vẫn giữ các lớp hiện có: luôn tải xuống, `nosniff`, `sandbox`.
- Lúc quét, một nhân CPU bận 8–12 giây. Ảnh hưởng tới LMS chưa đo; phải đo ở staging trước khi lên production.
- VPS cần truy cập được `database.clamav.net`.

## 6. Tiêu chí hoàn thành
PDF chưa quét không tải về được qua mọi đường (kể cả tác giả, quản trị); EICAR, bom nén, PDF có mật khẩu bị chặn; trình quét hỏng hoặc bị dừng giữa chừng thì tệp vẫn đóng; tệp tải lên trước khi có tính năng này được đưa vào hàng chờ; e2e có trạng thái chờ và bị chặn; đo lại độ trễ API trong lúc quét.

## 7. Cần quyết định
| # | Câu hỏi | Đề xuất |
|---|---|---|
| V1 | Cách chạy | A, theo đợt |
| V2 | Tác giả có tải được PDF của mình khi chưa quét xong? | Không |
| V3 | PDF có mật khẩu | Từ chối |
| V4 | Ai nhận thông báo khi phát hiện virus | Tác giả và người điều hành cộng đồng đó |
