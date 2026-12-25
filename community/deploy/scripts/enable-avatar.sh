#!/usr/bin/env bash
# Chạy MỘT LẦN trên máy cài từ trước bản có ảnh đại diện dùng chung, sau deploy.sh. Chạy lại vô hại.
# Tạo role community_avatar (chỉ gọi được ba hàm của LMS), ghi /etc/community/avatar.env, khởi động lại community-sso.
# Không đụng sso.env, api.env, database LMS hay Caddy.
. "$(dirname "$(readlink -f "$0")")/lib.sh"
need_root
lock
[ -n "$(sql -d "$DB" -c "SELECT to_regprocedure('public.lms_avatar_get(uuid)')")" ] || die "database chưa có migration 0016; chạy deploy.sh trước"
avatar_env
# Migration chạy trước khi có role nên chưa cấp quyền; chạy lại để grants.sql cấp.
migrate "$(current)"
systemctl restart community-sso
say "community-sso đã có quyền đọc và đổi ảnh đại diện"
