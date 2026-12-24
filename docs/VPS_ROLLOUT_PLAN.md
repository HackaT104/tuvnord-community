# Kế hoạch lắp Community vào VPS của LMS

**Trạng thái:** đã duyệt 2026-12-24: giữ 4 GB, mở thử cho nhóm nhỏ. Đang ở V0. Chưa chạm VPS, DNS, Caddy hay LMS. Thay ST3–ST6 của `PHASE5_STAGING_PLAN.md` (ADR-026).

## 1. Sau khi xong, người dùng thấy gì
Đăng nhập LMS, bấm "Cộng đồng" trên menu là vào thẳng, không đăng nhập lại. Khóa học và vai trò lấy từ LMS. Trên thanh của Community có đường về LMS.

```
Trình duyệt ─443─> Caddy ─┬─ lms.tuvnordvn.com ───────> lms-api        (không sửa cấu hình)
                          └─ community.tuvnordvn.com ─> community-api ─> community-db (container riêng, cổng 5433)
                                                             └─ chỉ đọc ─> 3 đối tượng community_export trong database LMS
```

## 2. Các bước
| Bước | Việc | Ai làm | Ảnh hưởng LMS |
|---|---|---|---|
| V0 | Chạy `preflight.sh` (chỉ đọc), gửi kết quả | Bạn | không |
| V1 | Sửa các mục CHẶN; chụp snapshot VPS; có bản sao lưu LMS mới và **thử khôi phục được** | Bạn, theo hướng dẫn | không |
| V2 | Viết trang `/sso/authorize`, mục menu và cờ nhóm thử trong mã LMS; thử với bản LMS chạy ở máy phát triển | Tôi nếu có mã nguồn, hoặc người phụ trách LMS (`LMS_INTEGRATION.md` mục 7) | chưa |
| V3 | Chạy hai file SQL tạo `community_export` trên database LMS; phát hành LMS bản mới, cờ đang tắt | Bạn | thêm schema mới, không sửa bảng cũ; LMS khởi động lại một lần |
| V4 | Thêm DNS; `install.sh`, `deploy.sh`, cuối cùng mới `--with-caddy` | Bạn, theo hướng dẫn | Caddy nạp lại cấu hình, không ngắt |
| **🛑** | Báo cáo, duyệt mở nhóm thử | | |
| V5 | Mở cho 10–20 người nội bộ trong 1 tuần, theo dõi theo mục 3 | | |
| **🛑** | Báo cáo số đo, duyệt mở cho mọi người | | |
| V6 | Bật menu cho mọi người | Bạn | |

Cài ngoài giờ học (V3, V4). Không build trên VPS: gói phát hành do CI tạo.

## 3. Ngưỡng dừng trong lúc thử
| Đo | Dừng Community khi |
|---|---|
| RAM khả dụng | dưới 500 MB ngoài lúc quét, hoặc swap tăng liên tục |
| LMS | thời gian phản hồi tăng quá 20% so với tuần trước khi cài, hoặc có lỗi 5xx mới |
| Tiến trình bị dừng vì hết RAM | bất kỳ tiến trình nào ngoài `clamscan` |

RAM là ràng buộc chính: máy 4 GB, lúc quét PDF ước tính còn khoảng 0,7 GB. Chủ dự án chọn giữ 4 GB cho đợt thử; xem lại trước V6 theo số đo.

## 4. Gỡ ra
- **Tắt nhanh, dưới 1 phút:** tắt cờ menu ở LMS, `systemctl stop community-api community-scan`. LMS không phụ thuộc gì vào Community.
- **Gỡ hẳn:** bỏ dòng `import` trong Caddyfile, nạp lại Caddy, dừng container `community-db`, thu quyền role `community_reader`.

## 5. Rủi ro chấp nhận khi bỏ staging
- Chưa đo dưới tải trên máy thật; con số đầu tiên đến từ nhóm thử.
- Sự cố ở mức máy (đầy đĩa, hết RAM, lỗi nhân) ảnh hưởng cả hai hệ thống. Giới hạn của systemd và Docker giảm chứ không loại bỏ.
- LMS bị xâm nhập thì Community trên cùng máy cũng bị, và ngược lại nếu kẻ tấn công lên được quyền root.
- Sao lưu của Community vẫn phải có bản ngoài máy trước V6 (S5); pentest (S6) và người nhận cảnh báo (S4) cũng cần trước V6.
