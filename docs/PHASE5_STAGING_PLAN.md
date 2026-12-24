# Phase 5 — Kế hoạch dựng staging

**Trạng thái:** ST0–ST2 đã xong. ST3–ST6 thay bằng `VPS_ROLLOUT_PLAN.md`: chủ dự án chọn chạy chung VPS với LMS (ADR-026).

## 1. Mục tiêu
Trả lời bằng số đo bốn câu hỏi trước khi bàn tới production:
1. Community có chạy chung với LMS trên máy 4 vCPU/3,8 GB mà không làm LMS chậm đi, kể cả lúc quét virus không?
2. Các giới hạn và cô lập trong unit systemd có tác dụng thật không?
3. Cài, nâng cấp, quay lui, sao lưu và khôi phục có làm được bằng script, không cần nhớ tay không?
4. Mọi thứ có chạy đúng qua HTTPS và Caddy, trên Chrome, Firefox và Safari không?

**Ngoài phạm vi:** triển khai lên VPS production (P6, duyệt riêng); nối LMS thật; T7.

## 2. Những thứ còn thiếu trong mã
Rà mã cho thấy **chưa thể đem bản hiện tại lên máy chủ**:

| Thiếu | Hậu quả nếu bỏ qua |
|---|---|
| `community-api` luôn dùng LMS giả nằm trong bộ nhớ (`main.rs`), chưa có client gọi LMS qua HTTP | Không ai đăng nhập được. Sau khi khởi động lại, LMS giả không còn biết ai, nên việc đồng bộ sẽ coi người dùng là đã bị xóa |
| Không có bước chạy migration khi triển khai | Phải gõ tay từng file |
| Chưa có unit cho `community-api`, cấu hình Caddy, cấu hình PostgreSQL, gói phát hành | Không cài được |
| Chưa có script sao lưu và khôi phục (database và thư mục tệp) | Không được go-live |
| Chưa có số liệu vận hành; lỗi chỉ nằm trong log | Trình quét hỏng hoặc LMS trả sai mà không ai biết |

## 3. Môi trường đề xuất
```
Internet ──443──> Caddy ──> community-api ──> PostgreSQL 17 (Docker)
                    │            └─ thư mục tệp <── community-scan
                    ├──> LMS giả (trang đăng nhập + API theo hợp đồng SSO)
                    └──> "LMS thế chỗ": chiếm RAM và CPU như LMS thật
Máy khác ──> tạo tải và kiểm thử
```
- **Máy riêng**, cùng cỡ VPS hiện tại: 4 vCPU, 4 GB RAM, Ubuntu 24.04. Không dùng VPS production.
- **LMS thế chỗ:** chiếm khoảng 0,8 GB và trả lời yêu cầu nhẹ liên tục. Độ trễ của nó khi Community bận cho biết ảnh hưởng tới LMS. Đây là mô phỏng, không thay được số đo trên máy thật.
- **LMS giả:** dịch vụ riêng, có mật khẩu cho từng tài khoản thử và giới hạn số lần thử. Staging mở ra Internet, nên một trang "chọn người để đăng nhập" không mật khẩu là không chấp nhận được. Binary này không nằm trong gói production.
- **Dữ liệu:** chỉ dữ liệu giả sinh bằng script. Không chép database hay tệp từ production.
- **Bí mật:** sinh ngay trên máy staging, quyền 0600. Không dùng lại bí mật nào của production.
- Chặn công cụ tìm kiếm lập chỉ mục; giao diện có dải chữ "Môi trường thử".

## 4. Các bước
### ST0 — Bổ sung mã (không cần máy chủ)
- Client LMS qua HTTP theo `LMS_INTEGRATION.md`: ký HMAC, giới hạn thời gian chờ, kiểm TLS, phân biệt "không tìm thấy" với "LMS lỗi" (nhầm hai cái này sẽ khóa tài khoản).
- Dịch vụ LMS giả dùng đúng hợp đồng đó. Bỏ LMS trong bộ nhớ khỏi bản phát hành.
- Lệnh migration chạy bằng role `community_owner`; từ chối chạy khi phiên bản database mới hơn mã.
- Số liệu vận hành ở cổng nội bộ: hàng đợi outbox, số tệp chờ quét và tuổi tệp cũ nhất, lần đồng bộ LMS gần nhất, kết nối WebSocket.
- Bản hợp đồng SSO hoàn chỉnh để gửi người phụ trách LMS.

**Xong khi:** e2e thật đăng nhập qua HTTP tới LMS giả; khởi động lại API không khóa ai; test LMS trả 404, 500, chậm và sai chữ ký.

### ST1 — Đóng gói và script
- Gói phát hành do CI tạo: binary, web, migration, unit, mã băm SHA-256.
- Unit `community-api`, `community-scan`, `community-freshclam`; PostgreSQL trong Docker có giới hạn RAM và cỡ log; Caddy với CSP, HSTS, tải lên 5 MB trong 120 giây, giới hạn bộ đệm cho client chậm.
- Script `install`, `deploy`, `rollback`, `backup`, `restore`; chạy lại nhiều lần vẫn an toàn. `deploy` luôn sao lưu trước migration và tự quay lui khi `/readyz` không đạt.
- Cảnh báo gửi tới người trực (kênh chọn ở §7).

### ST2 — Diễn tập trên máy CI (chưa tốn chi phí thuê máy)
Máy CI là Ubuntu 24.04 có systemd và Docker, nên cài được toàn bộ bằng chính các script ở ST1:
- Cài từ máy trống, đăng nhập, đăng bài, chat, quét EICAR, nâng cấp, quay lui, sao lưu, xóa sạch, khôi phục.
- Thử từng cô lập: từ trong unit quét, cố ra mạng và cố ghi vào thư mục tệp đều phải bị chặn; vượt `MemoryMax` thì chỉ `clamscan` bị dừng, tệp vẫn khóa.
- Chạy `freshclam` thật.

**🛑 Dừng báo cáo.** Tới đây chưa cần quyết định nào ở §7.

### ST3 — Dựng máy staging
Bạn tạo máy và tên miền; tôi cung cấp hướng dẫn từng bước. Tường lửa chỉ mở 80, 443 và SSH bằng khóa. Triển khai bằng đúng gói đã diễn tập.

### ST4 — Đo
| Đo | Cách |
|---|---|
| RAM | Rảnh; 200 người đang mở chat; lúc quét; quét trùng lúc cập nhật mẫu, lúc sao lưu |
| Ảnh hưởng tới LMS | Độ trễ của LMS thế chỗ: một mình, có Community, có Community đang quét |
| Community | Đọc, đăng, tìm kiếm, chat qua Caddy và HTTPS, tải tạo từ máy khác |
| Chờ quét PDF | Từ lúc tải lên tới lúc tải về được |
| Chạy bền | 24 giờ, đủ một lượt cập nhật mẫu, quét lại và sao lưu ban đêm |

**🛑 Dừng báo cáo**, kèm khuyến nghị giữ 4 GB hay nâng RAM.

### ST5 — Diễn tập sự cố
Tắt đột ngột API, database, cả máy; đầy đĩa; LMS ngừng, trả sai hàng loạt; mẫu virus quá cũ; bản phát hành hỏng phải quay lui; **khôi phục từ bản sao lưu trên một máy trống** và đối chiếu số bài, số tệp, mã băm. Mỗi sự cố phải có cảnh báo tới người trực. Kết quả viết thành sổ tay vận hành.

### ST6 — Bảo mật và trình duyệt
- Quét tự động (DAST), rà cấu hình TLS, header và tường lửa; thử lại các kịch bản lạm dụng của `SECURITY.md` §6 qua Caddy, gồm giả mạo địa chỉ IP trong header.
- Chrome, Firefox, Safari và iPhone thật: đăng nhập, chat, tải tệp, bàn phím ảo.
- Pentest độc lập. Tự kiểm không thay được pentest, vì người viết mã dễ bỏ sót giả định của chính mình.

**🛑 Dừng báo cáo**, kèm danh sách điều kiện còn lại trước P6.

## 5. Ngưỡng đạt (đề xuất, chỉnh sau lần đo đầu)
| Hạng mục | Đạt |
|---|---|
| RAM khả dụng bình thường / lúc quét | ≥ 1,2 GB / ≥ 500 MB |
| Swap và OOM | không tăng swap liên tục; không tiến trình nào ngoài `clamscan` bị dừng |
| p95 của LMS thế chỗ khi Community bận | tăng không quá 20% |
| p95 đọc / đăng / chat của Community | < 200 / < 400 / < 200 ms |
| PDF tới lúc tải được | 95% dưới 1 phút |
| Quay lui bản phát hành | dưới 5 phút |
| Khôi phục trên máy trống | dưới 1 giờ, dữ liệu khớp |
| Chạy bền 24 giờ | 0 lỗi 5xx ngoài lúc diễn tập; RAM không tăng dần |

Ước tính RAM lúc quét là khoảng 0,7 GB, **thấp hơn ngưỡng cảnh báo 800 MB** của Phase 0. Nếu số đo xác nhận, cảnh báo sẽ kêu mỗi lần quét, và có ba lựa chọn: nâng VPS lên 8 GB (tốt nhất), quét ở máy khác, hoặc tạm không nhận PDF.

## 6. Rủi ro
| Rủi ro | Cách xử lý |
|---|---|
| Hợp đồng SSO chưa được phía LMS xác nhận; mã LMS chưa ai trong dự án xem | **Rủi ro lớn nhất với ngày go-live.** Gửi hợp đồng sau ST0, làm song song |
| Staging khác máy thật (CPU, đĩa, hàng xóm dùng chung) | Cùng nhà cung cấp, cùng cấu hình; ghi rõ giới hạn của số đo |
| Staging bị xâm nhập | Không có dữ liệu hay bí mật thật; tên miền riêng; tắt máy khi không dùng |
| Khóa SSH của staging lộ | Khóa chỉ mở được máy staging, thu hồi được, không đi qua hội thoại hay repo |

## 7. Cần quyết định
S1–S3 cần trước ST3, các mục còn lại cần trước bước ghi trong bảng. ST0–ST2 bắt đầu được ngay.

| # | Câu hỏi | Đề xuất | Cần trước |
|---|---|---|---|
| S1 | Máy staging | VPS riêng 4 vCPU/4 GB, cùng nhà cung cấp với VPS hiện tại | ST3 |
| S2 | Tên miền | Một tên miền riêng, không nằm dưới `tuvnordvn.com`: không phải sửa DNS production, và nếu staging bị xâm nhập thì trình duyệt không coi nó cùng site với LMS | ST3 |
| S3 | Ai triển khai | GitHub Actions, bấm tay, dùng khóa SSH chỉ cho staging do bạn tự lưu vào GitHub. Cách khác: bạn chạy script trên máy | ST3 |
| S4 | Kênh cảnh báo và người trực | Email nhóm vận hành | ST5 |
| S5 | Mất tối đa bao nhiêu dữ liệu, sao lưu để ở đâu, giữ bao lâu | 24 giờ; mã hóa, để ngoài máy chủ; giữ 30 ngày | ST5 |
| S6 | Pentest | Bên thứ ba độc lập | ST6 |
| S7 | Người phụ trách mã LMS để chốt hợp đồng SSO | Bạn chỉ định | càng sớm càng tốt |

---
## Tiến độ ST0 (2026-12-23)
**Chủ dự án quyết định:** Community chỉ đọc dữ liệu LMS, bài viết ở database riêng (ADR-025). Vì vậy mục (a) của ST0 đổi từ client HTTP có chữ ký sang đọc view trong database LMS; LMS giả dùng chung file SQL đó. Các mục còn lại giữ nguyên.

| Mục | Kết quả |
|---|---|
| Kết nối LMS | `crates/lms`, `deploy/lms/community_export.sql` |
| LMS giả | `crates/fake-lms`: mật khẩu từng tài khoản, khóa 15 phút sau 10 lần sai; không nằm trong gói production |
| Migration | `community-migrate`: chỉ chạy bằng `community_owner`, từ chối khi database mới hơn; API không khởi động khi database cũ hơn mã |
| Số liệu vận hành | `METRICS_BIND` (chỉ nhận địa chỉ trong máy), đường dẫn `/metrics` |
| Tài liệu gửi LMS | `LMS_INTEGRATION.md` |

**Còn thiếu để chạy với LMS thật:** cấu trúc bảng LMS để viết hai view, và một trang `/sso/authorize` do phía LMS thêm (S7).
**Lưu ý cho staging:** LMS giả cần database riêng, cùng cluster hoặc khác đều được.

## Tiến độ ST1 (2026-12-23) — xong
Gói phát hành, unit, PostgreSQL, Caddy và các script nằm ở `community/deploy`; hướng dẫn ở `OPERATIONS.md`. Mỗi lần đẩy mã, CI cài gói lên máy trống (systemd, Docker, Caddy 2.11.9) rồi diễn tập: đăng nhập qua HTTPS, nâng cấp, gói bị sửa, bản hỏng tự quay lại, quay lui, sao lưu, khôi phục, cảnh báo, khởi động lại database.

**Chưa kiểm, để ST2:** quét EICAR qua unit, `freshclam` thật, các cô lập của unit (mạng, ghi tệp, vượt RAM), khôi phục trên máy trống.
**Giới hạn:** dữ liệu diễn tập rất ít nên thời gian khôi phục không nói lên gì; nâng cấp mới thử giữa hai bản cùng lược đồ; chưa có bản sao lưu ngoài máy (S5) và chưa có nơi nhận cảnh báo (S4).

**Trạng thái ghi danh LMS** (người của LMS suy ra, chưa đối chiếu mã): `active` và `completed` được đọc và viết; `withdrawn` chờ xác nhận chỉ đọc hay không xem được. `due_at` không phải hạn truy cập. Đã nhận cấu trúc bảng; hai view ở `community/deploy/lms/community_views.sql`.

## Tiến độ ST2 (2026-12-23) — xong
Bài diễn tập (`rehearsal.sh`, `rehearsal_st2.sh`) đạt 66 kiểm tra trên máy CI, chạy lại ở mỗi lần đẩy mã. Phần mới:
- **Chat** qua HTTPS và WebSocket. Cắt kết nối nghe tin của API: khoảng 1 giây sau máy chủ báo trình duyệt tải lại, không mất tin.
- **Quét virus** bằng bộ mẫu thật do `freshclam` tải: PDF chứa EICAR bị chặn, PDF sạch được mở khóa, khoảng 10 giây cho một đợt 2 tệp nhỏ. Đỉnh RAM 1.013–1.035 MB trên trần 1.300 MB.
- **Thiếu RAM:** chỉ `clamscan` bị dừng; tệp vẫn khóa, được quét lại khi đủ RAM; API không bị ảnh hưởng.
- **Cô lập:** unit quét không ra được internet, không hỏi được DNS, không ghi được vào thư mục tệp, không đọc được tệp mật khẩu. Unit API không ra được internet.
- **Mất máy:** xóa sạch rồi dựng lại từ một bản sao lưu; câu hỏi, chat, tệp giống hệt.

**Lỗi tìm ra và đã sửa:** `install.sh` để lại Caddyfile đã sửa khi Caddy không nạp được (có thể làm sập các trang khác ở lần khởi động sau); máy mới không có bộ mẫu virus tới 1 giờ sáng; unit quét còn hỏi được DNS.

**Giới hạn:** dữ liệu rất ít; chưa đo dưới tải; unit API vẫn hỏi được DNS; chưa chạy với LMS thật; máy CI không phải VPS thật.
