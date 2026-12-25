# Vận hành Community

**Trạng thái:** các script được diễn tập tự động trên máy CI dùng một lần mỗi lần đẩy mã (`community/deploy/scripts/rehearsal.sh`). Chưa chạy trên máy chủ nào.

Cần: Ubuntu 24.04, Docker có `docker compose`, Caddy từ 2.7 trở lên, quyền root.

## Cài lần đầu
Giải nén gói phát hành, rồi trong thư mục `deploy/scripts`:
```bash
LMS_DATABASE_URL='postgres://community_reader:MAT_KHAU@127.0.0.1:5432/TEN_DATABASE' ./install.sh --domain TEN_MIEN --lms-authorize-url https://TEN_MIEN_LMS/sso/authorize
```
`install.sh` không đụng tới Caddy nếu không có `--with-caddy`. Có cờ đó thì nó thêm **một dòng import** vào Caddyfile, kiểm tra, và trả lại tệp cũ nếu cấu hình sai.

## Việc hằng ngày
Các script nằm ở `/opt/community/current/deploy/scripts/`.

| Việc | Lệnh |
|---|---|
| Triển khai | `deploy.sh community-<phiên bản>.tar.gz` (kèm tệp `.sha256`) |
| Quay lại bản trước | `rollback.sh` |
| Sao lưu ngay | `systemctl start community-backup` |
| Khôi phục | `restore.sh /var/backups/community/<bản> --yes` |
| Xem log | `journalctl -u community-api` |

- `deploy.sh` luôn sao lưu trước khi đổi lược đồ, và tự quay lại bản cũ nếu bản mới không sẵn sàng sau 30 giây.
- `rollback.sh` không đụng tới dữ liệu. Vì vậy mỗi migration phải tương thích với bản mã liền trước.
- `restore.sh` không xóa dữ liệu đang có: database cũ được đổi tên, thư mục tệp được chuyển sang bên, tên mới in ra ở cuối. Mọi người phải đăng nhập lại. Cần chỗ trống bằng dữ liệu hiện có.

## Lịch chạy (giờ Việt Nam)
0 giờ sao lưu · 1 giờ cập nhật mẫu virus · 2 giờ quét lại PDF · 5 phút một lần kiểm tra và cảnh báo.

## Cảnh báo
`community-check` báo khi: dịch vụ dừng, API không sẵn sàng, thông báo hoặc tệp chờ quét bị dồn, LMS trả sai hoặc không đồng bộ được 30 phút, RAM khả dụng dưới 500 MB, ổ đĩa trên 85%, không có bản sao lưu trong 26 giờ, mẫu virus cũ quá 3 ngày. Mỗi vấn đề báo một lần, nhắc lại sau 6 giờ, và báo khi hết.

Nơi nhận: tệp thực thi `/etc/community/alert`, nhận nội dung qua stdin. Chưa có tệp này thì cảnh báo **chỉ nằm trong journal** (chờ quyết định S4). Cả máy chết thì không có cảnh báo nào: cần thêm dịch vụ theo dõi từ bên ngoài.

## Sao lưu
`/var/backups/community`, giữ 7 ngày. **Chưa có bản ngoài máy và chưa mã hóa** (chờ quyết định S5): hỏng ổ đĩa là mất cả dữ liệu lẫn bản sao lưu. Phải xong trước khi có người dùng thật.

## Tệp trên máy
| Đường dẫn | Nội dung |
|---|---|
| `/opt/community/releases`, `current` | các bản phát hành (giữ 5), bản đang chạy |
| `/etc/community` | cấu hình và mật khẩu (0600, root), sinh ngẫu nhiên lúc cài |
| `/var/lib/community/uploads` | tệp đính kèm |
| volume Docker `community-pgdata` | database |

## Dựng lại khi mất cả máy
Cần: gói phát hành, một bản sao lưu nằm NGOÀI máy (quyết định S5, hiện chưa có), địa chỉ và mật khẩu đọc LMS.
1. `install.sh` như máy mới. Mật khẩu database của Community được sinh mới, không cần giữ mật khẩu cũ.
2. `deploy.sh <gói>`, cùng phiên bản hoặc mới hơn bản đã sao lưu.
3. `restore.sh <thư mục sao lưu> --yes`. Mọi người phải đăng nhập lại.

Bộ mẫu virus tự tải ngay sau lần triển khai đầu; trong lúc chờ, PDF mới bị khóa.

## Ảnh đại diện dùng chung với LMS (ADR-028)
Máy cài mới: `install.sh` tự tạo role và `/etc/community/avatar.env`. Máy cài từ trước migration 0016: sau `deploy.sh`, chạy một lần `sudo /opt/community/current/deploy/scripts/enable-avatar.sh`, rồi thêm khối `@community_avatar` trong `deploy/caddy/lms-sso.caddy` vào `/etc/community/lms-sso.caddy`, `caddy validate`, `systemctl reload caddy`. Ảnh trả 503 trong khi đăng nhập vẫn chạy: xem `journalctl -u community-sso`, thường là thiếu `avatar.env`.

## Số chưa đọc cho LMS (ADR-031)
Dùng chung role và `avatar.env` với ảnh đại diện. Máy có `/etc/community/lms-sso.caddy` từ trước bản này: đổi đúng một dòng, sau khi người quản trị đồng ý, rồi `caddy validate` và `systemctl reload caddy`:
```
@community_avatar path_regexp ^/sso/(avatar|unread|avatars/([1-9]|1[0-9]|2[0-4])\.webp)$
```
Chưa đổi thì LMS trả 404 ở `/sso/unread`, các phần khác không ảnh hưởng. `503`: xem `journalctl -u community-sso`.

## Ảnh bìa khóa học (ADR-030)
`community-api` tự chép từ LMS lúc khởi động và 5 phút một lần; không cần cấu hình gì (`LMS_HTTP_URL=http://127.0.0.1:8080` nằm trong unit). Muốn cập nhật ngay: `systemctl restart community-api`. Ảnh không đổi thì xem `journalctl -u community-api | grep 'ảnh bìa'`. LMS lỗi thì ảnh đang có vẫn giữ. LMS đổi cổng: tạo `/etc/systemd/system/community-api.service.d/lms.conf` ghi đè biến này (đừng sửa unit, `deploy.sh` sẽ chép đè).
