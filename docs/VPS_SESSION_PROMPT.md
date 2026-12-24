# Nhiệm vụ: cài TÜV NORD Learning Community lên VPS này, cạnh LMS đang chạy

Bạn là Claude Code chạy trên VPS production. LMS (`lms.tuvnordvn.com`) đang có người dùng thật. Trả lời bằng tiếng Việt, ngắn gọn.
Repo: `HackaT104/tuvnord-community` (riêng tư). Gói cài `community-<phiên bản>.tar.gz` và tệp `.sha256` nằm cùng thư mục với tệp này.
Đích đến: `https://community.tuvnordvn.com` chạy được, đăng nhập bằng **trang đăng nhập LMS có sẵn**, chỉ mở cho nhóm thử.

## Quy tắc bắt buộc
1. **Không sửa LMS:** không sửa, build lại, khởi động lại hay cập nhật `lms-api`, giao diện LMS, tệp env của LMS, container `lms-db`; không ghi, sửa, xóa dữ liệu hay bảng nào đang có.
2. Chỉ có **hai chỗ chạm vào phần dùng chung**, mỗi chỗ phải nói rõ sẽ làm gì và chờ tôi trả lời "đồng ý" trước khi làm:
   - Bước 3: thêm schema mới `community_export` (2 view, 1 bảng mã đăng nhập, 2 role) trong database LMS.
   - Bước 5: Caddy: thêm 1 dòng `import` cho site Community và 1 dòng `import` trong site LMS cho đúng đường dẫn `/sso/authorize`.
3. Dừng và hỏi khi có bất cứ điều gì khác tài liệu này. Không tự nghĩ cách vòng qua lỗi. Không sửa script trong gói.
4. Không in mật khẩu, nội dung tệp env, cookie, dữ liệu học viên ra màn hình. Truyền mật khẩu qua biến môi trường hoặc stdin, không qua tham số lệnh. Không chạy script với `set -x`.
5. Không chạy `apt upgrade`, không khởi động lại máy, Docker hay Caddy (chỉ `reload` Caddy). Trước mọi lệnh `apt`: `export NEEDRESTART_SUSPEND=1`.
6. Sau **mỗi** bước, kiểm LMS còn tốt: `systemctl is-active lms-api`; `curl -s -o /dev/null -w '%{http_code} %{time_total}\n' https://lms.tuvnordvn.com/`; container `lms-db` healthy; giờ khởi động của cả hai không đổi. Khác bước 0 thì gỡ ngay bước vừa làm rồi báo tôi.

## Bước 0 — Kiểm tra, chỉ đọc
- `sha256sum -c community-*.tar.gz.sha256`; giải nén vào thư mục mới; đọc `deploy/scripts/*.sh`, `deploy/lms/*.sql`, `deploy/caddy/*` trước khi chạy.
- `sudo bash deploy/scripts/preflight.sh community.tuvnordvn.com`
- Ghi lại mốc của LMS theo quy tắc 6, RAM trống, `sudo cp -a /etc/caddy/Caddyfile ~/Caddyfile.goc`.
- Xem site LMS trong Caddyfile có cấu trúc gì; LMS nghe ở cổng nào (dự kiến `127.0.0.1:8080`).
- Tên database LMS và role sở hữu các bảng `public.profiles`, `organizations`, `enrollments`, `courses`; có đủ các cột mà `community_views.sql` dùng không.
- `curl -s -w ' %{http_code}' http://127.0.0.1:8080/api/v1/me` không kèm cookie: đạt khi trả đúng `{"user":null} 200` (đã xác nhận 24/12), hoặc 401/403. **Có dữ liệu người dùng thì dừng.**
- Địa chỉ trang đăng nhập LMS (dự kiến `https://lms.tuvnordvn.com/login`).
- Vị trí id người dùng trong `/api/v1/me`: **đã chốt** `/user/profile/id` (id của `profiles`). Không cần hỏi lại, không tự tạo hay lấy phiên của ai.

**DỪNG. Báo kết quả.** Mục CHẶN về sao lưu LMS: không tự sửa. Báo cho tôi, đề nghị tôi chụp snapshot VPS, và chỉ đi tiếp khi tôi xác nhận đã có snapshot hoặc bản sao lưu LMS mới.

**Đã kiểm ở lần chạy trước (24/12), chỉ cần xác nhận không đổi:** database LMS tên `postgres`, role `postgres` sở hữu 4 bảng và không phải superuser; đủ cột; chưa có `community_export`; site LMS chỉ có một `reverse_proxy` tới `127.0.0.1:8080` và phần log.

**Thiếu cron:** được cài tiếp (Bước 1–6) nếu có bản sao lưu database LMS trong 48 giờ đã đọc thử trọn tệp **và** tôi xác nhận có snapshot. `preflight.sh` báo LƯU Ý cho mục này. Không tự cài gói cron. Không mở cho ai ngoài tôi khi LMS chưa có lịch sao lưu hằng đêm.

## Bước 1 — DNS (tôi làm)
Đưa tôi bản ghi cần thêm: `community.tuvnordvn.com`, loại A, trỏ về IP của VPS. Chờ tới khi `getent ahostsv4 community.tuvnordvn.com` ra đúng IP.

## Bước 2 — Sao lưu trước khi chạm database LMS
Dump riêng schema của database LMS ra tệp 0600 của root (`docker exec lms-db pg_dump --schema-only …`) để so sánh sau bước 3.

## Bước 3 — Phần chỉ đọc trong database LMS (chờ "đồng ý")
Chạy bằng role sở hữu các bảng, mỗi tệp trong một transaction (`psql -X -1 -v ON_ERROR_STOP=1`): `community_views.sql` rồi `community_export.sql`. Sau đó:
- Đặt hai mật khẩu ngẫu nhiên (`openssl rand -hex 24`) cho `community_reader` và `community_sso` qua stdin.
- Kiểm: `SELECT (SELECT count(*) FROM public.profiles), (SELECT count(*) FROM community_export.users)` phải bằng nhau.
- Kiểm: `community_reader` không đọc được `public.profiles`; `community_sso` không đọc được `community_export.users`.
- Dump schema lần nữa, `diff` với bản ở bước 2: chỉ được có thêm phần `community_export` và quyền của hai role mới.

Gỡ: `DROP SCHEMA community_export CASCADE; DROP ROLE community_reader, community_sso;`

## Bước 4 — Cài Community, chưa mở ra ngoài
```bash
export NEEDRESTART_SUSPEND=1
# LMS_DATABASE_URL, SSO_DATABASE_URL đặt trong môi trường, không gõ thẳng vào lệnh để khỏi nằm trong lịch sử:
#   postgres://community_reader:<mật khẩu>@127.0.0.1:5432/<database LMS>
#   postgres://community_sso:<mật khẩu>@127.0.0.1:5432/<database LMS>
export LMS_ME_ID_POINTER=/user/profile/id
# Mặc định đã đúng với LMS này, chỉ đặt khi khác: LMS_ME_URL, LMS_LOGIN_URL, LMS_COOKIE.
sudo --preserve-env=NEEDRESTART_SUSPEND,LMS_DATABASE_URL,SSO_DATABASE_URL,LMS_ME_URL,LMS_ME_ID_POINTER,LMS_LOGIN_URL,LMS_COOKIE \
  deploy/scripts/install.sh --domain community.tuvnordvn.com --lms-authorize-url https://lms.tuvnordvn.com/sso/authorize
sudo deploy/scripts/deploy.sh <đường dẫn đầy đủ tới community-….tar.gz>
```
**Không** dùng `--with-caddy` ở bước này. Kiểm: `community-api`, `community-scan`, `community-sso` đều active; `curl 127.0.0.1:8090/readyz` và `127.0.0.1:8093/healthz` trả 200; các cổng 5433, 8090, 8092, 8093 chỉ nghe `127.0.0.1`; RAM khả dụng trên 500 MB kể cả lúc `community-freshclam` chạy.

Trần RAM: API 512, database 512, cầu đăng nhập 64, quét hoặc cập nhật mẫu virus 1.300 MB (hai việc này dùng chung khóa nên không chạy cùng lúc). Cùng chạm trần thì còn khoảng 620 MB trên 3.011 MB khả dụng lúc trước khi cài. Đỉnh quét đo được trên máy CI là 1.035 MB. Đo lại khi đang quét; dưới 500 MB thì `systemctl stop community-scan` (PDF mới bị khóa, phần còn lại vẫn chạy) và báo tôi.

## Bước 5 — Caddy (chờ "đồng ý")
Cho tôi xem trước `diff` của Caddyfile, rồi:
1. Chạy lại đúng lệnh `install.sh` trên, thêm `--with-caddy`.
2. Thêm dòng `import /etc/community/lms-sso.caddy` vào **trong** khối `lms.tuvnordvn.com`. Khối đó dùng `route { }` hoặc có quy tắc khiến `/sso/authorize` không tới được dòng import thì dừng và hỏi.
3. `sudo runuser -u caddy -- caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile`. Đạt mới `sudo systemctl reload caddy`. Không đạt thì trả lại `~/Caddyfile.goc`.

Kiểm: trang Community có HTTPS; `https://lms.tuvnordvn.com/sso/authorize` không kèm tham số trả 400; LMS như cũ.

## Bước 6 — Mở cho đúng một người
Trong `/etc/community/sso.env`: `SSO_MODE=pilot`, `SSO_PILOT_USERS=<profiles.id của tôi>`, rồi `sudo systemctl restart community-sso`. Nhờ tôi thử: đã đăng nhập LMS thì vào thẳng; chưa đăng nhập thì được chỉ tới trang đăng nhập LMS; tài khoản khác bị từ chối.

**DỪNG. Báo cáo cuối:** việc đã làm, kết quả từng phép kiểm, RAM trước và sau, tốc độ LMS trước và sau, cách gỡ. Thêm người vào nhóm thử là quyết định của tôi. Không đặt `SSO_MODE=all`.

## Gỡ nhanh
- Tắt Community, LMS không ảnh hưởng: `sudo systemctl stop community-api community-sso community-scan`
- Gỡ khỏi Caddy: bỏ hai dòng `import`, `caddy validate`, `systemctl reload caddy`.
