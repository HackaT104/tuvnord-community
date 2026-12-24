#!/usr/bin/env bash
# Đóng gói bản phát hành từ kết quả build có sẵn: package.sh <phiên bản> <thư mục ra>. LMS giả không bao giờ nằm trong gói.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VER="${1:?thiếu phiên bản}" OUT="$(readlink -f "${2:?thiếu thư mục ra}")"
[[ "$VER" =~ ^[A-Za-z0-9._-]+$ ]] || { echo "phiên bản lạ" >&2; exit 1; }
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
D="$T/community-$VER"
mkdir -p "$D/bin"
for b in community-api community-scan community-migrate community-sso; do install -m 755 "$ROOT/target/release/$b" "$D/bin/"; done
cp -R "$ROOT/web/dist" "$D/web"
cp -R "$ROOT/deploy" "$D/deploy"
rm -f "$D/deploy/scripts/package.sh" "$D"/deploy/scripts/rehearsal*.sh
echo "$VER" >"$D/VERSION"
# shellcheck disable=SC2094
(cd "$D" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS)
tar czf "$OUT/community-$VER.tar.gz" --owner=0 --group=0 --sort=name -C "$T" "community-$VER"
(cd "$OUT" && sha256sum "community-$VER.tar.gz" >"community-$VER.tar.gz.sha256")
echo "$OUT/community-$VER.tar.gz"
