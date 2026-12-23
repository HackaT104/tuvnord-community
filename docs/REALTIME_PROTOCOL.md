# Giao thức realtime (WebSocket) — v0, Phase 4 T2

Nguồn: `crates/api/src/ws.rs`, `crates/realtime`. Khung là JSON dạng text. Client phải bỏ qua `type`/trường lạ.

## Kết nối
1. `POST /api/ws/ticket` (cookie phiên + `Origin`) → `201 {ticket, expires_in_secs}`. Vé dùng một lần, 30 s.
2. `GET /ws` (nâng cấp). `Origin` phải khớp chính xác; `503` + `Retry-After` khi hết chỗ.
3. Trong 5 s gửi: `{"type":"hello","ticket":"…","last_event_id":"…"|null,"channel_ids":["…"]}`.
4. Nhận (nếu có) các `event` phát lại hoặc `resync_required`, rồi `{"type":"ready","event_id","resume":"fresh|replayed|resync_required","channel_ids","denied_channel_ids"}`.

## Client → server
| type | Trường | Phản hồi |
|---|---|---|
| `subscribe` | `channel_ids` | `subscribed{channel_ids, denied_channel_ids}` (không phân biệt "không tồn tại" và "không có quyền") |
| `unsubscribe` | `channel_ids` | `unsubscribed{…, reason:"requested"}` |
| `send` | `topic_id, body_md, idempotency_key` (8–128 ký tự) | `ack{ref, replayed, message}` hoặc `error{ref, code, message}` (cùng mã với REST) |
| `ping` | | `pong{event_id}` — mọi sự kiện ≤ id này đã được gửi trước đó |

## Server → client
- `event{id, event, community_id, channel_id, topic{id,title,resolved,last_message_id}, message|null}`; `event` ∈ `chat.message.created`, `chat.message.changed`, `chat.topic.changed`. `message` cùng dạng với REST, đã áp quyền theo người nhận. Thả/bỏ reaction cũng phát `chat.message.changed`, `message.reactions[].mine` tính theo người nhận.
- `resync_required{event_id}`: có thể đã sót. Tải lại qua REST, rồi tiếp tục từ `event_id`. Đăng ký kênh vẫn giữ.
- `unsubscribed{channel_ids, reason:"access_lost"}`: mất quyền; có lại quyền cũng phải `subscribe` lại.

## Quy tắc cho client
1. **Đăng ký trước, tải REST sau.** Sự kiện đến giữa chừng áp đè lên bản tải.
2. Lưu `event_id` mới nhất từ `ready`, `event`, `pong`, `resync_required`; coi là chuỗi mờ, không so sánh lớn/nhỏ.
3. Áp `message` kiểu ghi đè theo `uid`, sắp xếp theo `message.id`. Nội dung là trạng thái **lúc gửi**, nên một `created` phát lại có thể đã mang bản sửa.
4. Gửi lại sau khi rớt mạng: dùng lại đúng `idempotency_key`.
5. Nối lại với backoff + jitter, trừ mã 4409.

## Mã đóng
| Mã | Ý nghĩa | Client |
|---|---|---|
| 1012 | máy chủ khởi động lại | nối lại sau vài giây |
| 1013 | tạm thời không phục vụ được | nối lại sau |
| 4400 | khung đầu sai / binary | lỗi lập trình |
| 4401 | vé sai/hết hạn, phiên kết thúc | xin vé mới; 401 thì đăng nhập lại |
| 4408 | không `hello` trong 5 s | nối lại |
| 4409 | bị kết nối mới hơn thay chỗ (> 5/người) | **không** tự nối lại |
| 4413 | nhận quá chậm | nối lại với `last_event_id` |
| 4429 | gửi khung quá nhanh | nối lại sau |

## Giới hạn (đã đối chiếu số đo T3, xem ADR-021; trần kết nối đổi bằng `WS_MAX_CONNS`)
2.000 kết nối · 5 kết nối/người · 200 kênh/kết nối · hàng đợi 256 khung · vòng đệm 10.000 sự kiện · phát lại ≤ 500 · khung vào ≤ 64 KB, 40 đột biến rồi 10/s (`subscribe` tính thêm 1 khung mỗi 20 kênh) · 200 kết nối đang bắt tay mỗi IP (quá ⇒ 503) · ping 25 s, coi là đứt sau 60 s im lặng · `send` dùng chung hạn mức chat (30/phút) và ghi (120/phút) với REST.
