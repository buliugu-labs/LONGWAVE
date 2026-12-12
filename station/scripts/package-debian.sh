#!/usr/bin/env bash
# 打 Longwave Station 的 Debian 包（.deb）
# 在 WSL2 / Linux 环境运行，需要：cargo（Rust 工具链）、dpkg-deb（Ubuntu/Debian 自带）
# 用法：bash scripts/package-debian.sh [输出目录，默认 dist]
set -euo pipefail
cd "$(dirname "$0")/.."

OUT_DIR="${1:-dist}"
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(dpkg --print-architecture)"
PKG="longwave-station"
STAGE_NAME="${PKG}_${VERSION}_${ARCH}"

echo "building LongwaveStation $VERSION (release, $ARCH)..."
cargo build --release --locked

# 动态链接自检：缺库的包发出去就是事故
if ldd target/release/LongwaveStation 2>/dev/null | grep -q 'not found'; then
    echo "error: missing shared libraries:" >&2
    ldd target/release/LongwaveStation | grep 'not found' >&2
    exit 1
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ROOT="$STAGE/$STAGE_NAME"

mkdir -p "$ROOT/DEBIAN" \
         "$ROOT/usr/local/bin" \
         "$ROOT/usr/share/doc/$PKG" \
         "$ROOT/etc/longwave-station" \
         "$ROOT/lib/systemd/system"

install -m 0755 target/release/LongwaveStation "$ROOT/usr/local/bin/LongwaveStation"
install -m 0644 README.md "$ROOT/usr/share/doc/$PKG/README.md"
install -m 0644 NOTICE    "$ROOT/usr/share/doc/$PKG/NOTICE"
install -m 0644 LICENSE   "$ROOT/usr/share/doc/$PKG/copyright"
install -m 0644 station.example.json "$ROOT/etc/longwave-station/station.example.json"

# systemd 服务：数据/配置全部落在 StateDirectory（/var/lib/longwave-station），
# 与 Docker 镜像的 /data 布局同构；装包后不自动启用，由管理员决定。
cat > "$ROOT/lib/systemd/system/longwave-station.service" <<'EOF'
[Unit]
Description=Longwave Station (self-hosted sync hub for AI terminals)
Documentation=https://github.com/buliugu-labs/LONGWAVE
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/LongwaveStation \
  --config /var/lib/longwave-station/station.json \
  --host 0.0.0.0 \
  --root /var/lib/longwave-station/webdav-data \
  --users-file /var/lib/longwave-station/users.json \
  --tokens-file /var/lib/longwave-station/tokens.json \
  --providers-file /var/lib/longwave-station/providers.json \
  --provider-secrets-file /var/lib/longwave-station/provider-secrets.json \
  --engine-dir /var/lib/longwave-station/engine-data \
  --log-file /var/lib/longwave-station/access.log
StateDirectory=longwave-station
Restart=on-failure
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

cat > "$ROOT/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Section: net
Priority: optional
Architecture: $ARCH
Maintainer: cn451000 <cn451000@users.noreply.github.com>
Homepage: https://longwave.buliugu.cloud:8443
Depends: libc6
Description: Longwave Station - self-hosted sync hub for AI terminals
 Longwave Station is a self-hosted server providing a WebDAV sync
 endpoint (/dav), an OpenAI-compatible AI proxy (/v1) and an admin
 console (/admin) for AI terminals. All data lives under
 /var/lib/longwave-station; see /usr/share/doc/longwave-station/.
EOF

cat > "$ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "configure" ] && command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "$ROOT/DEBIAN/postinst"

( cd "$ROOT" && find etc lib usr -type f -exec md5sum {} + | sort -k2 > DEBIAN/md5sums )

mkdir -p "$OUT_DIR"
DEB="$OUT_DIR/${STAGE_NAME}.deb"
rm -f "$DEB"
dpkg-deb --build --root-owner-group "$ROOT" "$DEB"
echo "done: $DEB"
