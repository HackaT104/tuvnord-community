# LICENSE & DEPENDENCY REVIEW (Gate 4)

Phương pháp: dự án Cargo tạm (edition 2024, Rust 1.97) chứa bộ dependency dự kiến; chạy `cargo check`, `cargo tree`, `cargo audit` 0.23.0 (RustSec: 1673 advisory). Đây là **ảnh chụp ngày 2026-12-21**, không phải bảo đảm lâu dài.

## 1. Phiên bản đã phân giải
axum 0.8.9 · tokio 1.55.0 · sqlx 0.8.6 · tower-http 0.6.11 · utoipa 5.5.0 · ammonia 4.2.7 · pulldown-cmark 0.13.6 · reqwest 0.12.28 · uuid 1.29.3. `cargo check`: OK (36 s), 321 gói trong Cargo.lock.
Có bản major mới hơn **chưa đánh giá**: sqlx 0.9.1, tower-http 0.7.1, utoipa 6.0.0. Quyết định: bắt đầu với bộ trên, nâng cấp sau bằng `cargo check` + test ở Phase 2 (không giả định tương thích).

## 2. Giấy phép
- Không có GPL/AGPL trong cây phụ thuộc đã phân giải (321 gói).
- MPL-2.0: `cssparser`, `dtoa-short` (qua `ammonia`) — copyleft theo file, chấp nhận được khi **không sửa** các file đó; ghi trong NOTICE.
- `r-efi`: MIT OR Apache-2.0 OR LGPL-2.1-or-later → chọn MIT.
- **Cần chạy `cargo deny check licenses` trong CI** (chưa chạy ở đây; deny.toml là việc Phase 2).

## 3. `cargo audit` — 2 cảnh báo, cả hai đã phân tích
| ID | Crate | Mức | Phân tích |
|---|---|---|---|
| RUSTSEC-2026-0459 | libsqlite3-sys 0.30.1 | 6.8 | Có trong Cargo.lock do sqlx-macros liệt kê mọi driver. `cargo tree -i libsqlite3-sys` → **không nằm trong đồ thị biên dịch** (đã kiểm). Không dùng SQLite. |
| RUSTSEC-2023-0071 | rsa 0.9.10 (Marvin) | 5.9 | Tương tự, `cargo tree -i rsa` → **không biên dịch** (đã kiểm). Không dùng RSA. |
Kết luận: **không ảnh hưởng binary theo bằng chứng `cargo tree`**; vẫn giữ trong CI và ghi nhận ngoại lệ có thời hạn. Cần xác nhận lại trên đồ thị target `x86_64-unknown-linux-gnu` khi có workspace thật (`cargo tree --target all` chưa chạy).

## 4. Tham chiếu & giấy phép mã nguồn nghiên cứu
| Repo | License | Cách dùng |
|---|---|---|
| Apache Answer | Apache-2.0 | học thiết kế; có thể tham khảo, ghi NOTICE nếu lấy đoạn |
| Zulip | Apache-2.0 | như trên |
| Discourse | GPL-2.0 | **chỉ học khái niệm, không chép** |
| Lemmy, realworld-axum-sqlx | AGPL-3.0 | **chỉ học khái niệm, không chép** |
| axum, tokio | MIT | OK |

## 5. Rủi ro chuỗi cung ứng & biện pháp
`cargo deny` (license, bans, sources), `cargo audit` hằng ngày trong CI, commit `Cargo.lock`, `--locked` khi build, `cargo auditable`, nguồn registry duy nhất crates.io, review khi thêm crate mới, `npm ci` + `npm audit` + lockfile cho frontend (chưa chạy: frontend chưa tồn tại).

## Phase 4 T2 — phụ thuộc thêm
Bật feature `ws` của axum ⇒ `tokio-tungstenite` 0.29, `tungstenite` 0.29, `sha1` (MIT hoặc MIT/Apache-2.0). Trực tiếp: `tokio-util` 0.7 (MIT). Chỉ dùng khi test: `tokio-tungstenite`, `futures-util` (sink). `cargo deny check` và `cargo audit` sạch sau khi thêm.

## Bổ sung T6 (xử lý ảnh)
`image` 0.25.10 (chỉ bật png, jpeg, webp) và `gif` 0.14.2: MIT/Apache-2.0. Kéo theo `png`, `zune-jpeg`, `zune-core`, `image-webp`, `weezl`, `fdeflate`, `flate2`, `miniz_oxide`, `bytemuck`, `byteorder-lite`, `color_quant` (MIT/Apache-2.0/Zlib/Unlicense), `moxcms`, `pxfm` (BSD-3-Clause/Apache-2.0). `cargo deny`/`cargo audit` sạch ngày 23/12/2026. Không thêm gói npm.
