# Benchmark T3 — Hub WebSocket: tải, độ trễ, RAM

**Môi trường:** container 4 vCPU/16 GB, PostgreSQL 16.15 cấu hình mặc định (`fsync=on`), API bản release, **bộ sinh tải, API và PG dùng chung 4 nhân**, loopback, không TLS, không Caddy. Số tuyệt đối **không ngoại suy được** cho VPS (CPU khác, RAM chung với LMS). Mỗi dòng là MỘT lần chạy 6–25 s, không phải soak.
**Chạy lại:** `bench/ws.sh up <người> <người/community>`, `bench/ws.sh run …`, `bench/ws.sh down` (mã: `crates/api/examples/ws_load.rs`).
**Cách đo:** vòng gửi mở (nhịp không chờ phản hồi). Trễ = từ lúc client gửi tới lúc MỖI người nhận nhận được, gồm cả ghi DB. Giới hạn 30 tin/phút/người giữ nguyên. "Đủ khung" = số khung nhận được đúng bằng số tin × số người trong kênh.

## Kết quả (bản cuối)
### Nhiều kênh, mỗi kênh 100 người online; 2.000 kết nối
| Tin/giây | Đủ khung | ack p50/p95 (ms) | Trễ p50/p95/p99 (ms) | CPU nhân API / PG |
|---|---|---|---|---|
| 50 | 40.000/40.000 | 7,6 / 11 | 12 / 16 / 110 | 0,17 / 0,44 |
| 150 | 120.000/120.000 | 10 / 15 | 15 / 22 / 26 | 0,50 / 1,45 |
| 300 | 240.000/240.000 | 20 / 35 | 32 / 55 / 81 | 0,54 / 2,22 |
| 500 (đo TRƯỚC khi chỉnh bộ đệm TCP) | 400.000/400.000 | 2.321 / 4.372 | 2.393 / 4.429 / 4.562 | 0,58 / 2,59 |

Điểm gãy nằm giữa 300 và 500 tin/giây. Nút thắt là đường GỬI (ack chậm ngang với trễ phát; PG chiếm phần lớn CPU), không phải hub. Lần đo 300/s ngay trước khi chỉnh bộ đệm TCP cho p95 = 552 ms ⇒ **300/s nằm sát ngưỡng, kết quả dao động**.

### Một kênh rất đông
| Người online | Tin/giây | Khung/giây | Trễ p50/p95 (ms) | CPU API | RSS |
|---|---|---|---|---|---|
| 2.000 | 20 | 40.000 | 38 / 48 | 0,70 | 51 MB |
| 5.000 | 5 | 25.000 | 89 / 122 | 0,55 | 102 MB |
| 5.000 | 20 | 98.000 | 134 / 185 | 1,31 | 110 MB |

### RAM
| Kết nối rỗi | RSS |
|---|---|
| 0 | 10 MB |
| 1.000 | 27 MB |
| 3.000 | 57 MB |
| 5.000 | 87 MB |

≈ **15–17 KB RSS mỗi kết nối**. 12 lượt nối/ngắt 2.000 kết nối: 42 → 45 MB rồi đứng yên. RSS **không** gồm bộ đệm TCP của kernel.

## Ba vấn đề tìm ra và đã sửa
| Vấn đề | Trước | Sau |
|---|---|---|
| Dispatcher phát từng sự kiện, dùng chung pool với request: quá tải thì thông lượng phát **sụt** | 200 tin/s: p95 2.218 ms; 300 tin/s: p95 6.854 ms | Gom lô theo kênh + pool riêng 5 kết nối: 300 tin/s p95 55 ms |
| Máy chủ không tắt Nagle: ack/sự kiện chờ delayed ACK | 150 tin/s: ack p95 44 ms, trễ p95 57 ms | ack p95 15 ms, trễ p95 22 ms (gồm cả tác động của gom lô) |
| Client không đọc: dữ liệu tồn ở bộ đệm TCP của kernel, ngoài hàng đợi của hub, không hiện trong RSS | 300 client đứng im: **438 MB** RAM kernel | Trần bộ đệm gửi: 60 MB; cả 300 bị ngắt trong ~10 s |

## Chưa đo
Soak ≥ 1 giờ (T8); tải trộn chat + Q&A + tìm kiếm; qua Caddy/TLS và mạng có trễ thật; PG 17; hàng nghìn người cùng nối lại sau khi khởi động lại (kể cả phát lại); trần thông lượng khi mọi tin vào MỘT topic (các lần đo trải trên 10 topic/kênh); client chỉ chậm chứ không đứng hẳn.
