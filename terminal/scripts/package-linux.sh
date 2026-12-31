#!/usr/bin/env bash
# 打 Longwave 终端 Linux 包：deb + 免安装 tar.gz（Debian 系）
# 在 WSL2 / Linux 运行，需要：cargo（Rust 工具链）、dpkg-deb、curl（验证用，缺了只跳过 HTTP 检查）
# 用法：bash terminal/scripts/package-linux.sh [输出目录，默认 <repo>/release]
# 产物（输出目录）：
#   longwave_<ver>_<arch>.deb              （/usr/bin/longwave + longwave-server + /usr/share/longwave/static + .desktop）
#   Longwave-<ver>-linux-<arch>.tar.gz     （usr/ 前缀便携包：解压即可跑，或 tar -C / -xzf 系统安装）
#   各产物同名 .sha256
set -euo pipefail
# WSL root 非交互 shell 不读 .profile，cargo 在 ~/.cargo/bin 里得手动挂上
export PATH="/root/.cargo/bin:${HOME}/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
TERMINAL_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"     # terminal/
REPO_DIR="$(cd "$TERMINAL_DIR/.." && pwd)"       # LONGWAVE/
WS="$TERMINAL_DIR/longwave"                      # Rust workspace

OUT_DIR="${1:-$REPO_DIR/release}"
VER="$(grep -m1 '^version' "$WS/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(dpkg --print-architecture)"              # amd64 / arm64
case "$ARCH" in
  amd64) LINUX_ARCH="x64" ;;
  arm64) LINUX_ARCH="aarch64" ;;
  *) LINUX_ARCH="$ARCH" ;;
esac
PKG=longwave

echo "== 1) sync source to /root/lw-terminal-build (9p 上 cargo 太慢，先落本地盘) =="
BUILD=/root/lw-terminal-build
rm -rf "$BUILD"
mkdir -p "$BUILD"
( cd "$WS" && tar --exclude='./target' --exclude='./web-ui/node_modules' --exclude='./web-ui/build/server' -cf - . ) | tar -xf - -C "$BUILD"
grep -m1 '^version' "$BUILD/Cargo.toml"

echo "== 2) build lw-server $VER (release, $ARCH) =="
cd "$BUILD"
cargo build --release --locked -p lw-server
BIN="$BUILD/target/release/longwave-server"
[ -x "$BIN" ] || { echo "error: binary missing" >&2; exit 1; }

echo "== 3) dynamic-link self-check =="
if ldd "$BIN" 2>/dev/null | grep -q 'not found'; then
  echo "error: missing shared libraries:" >&2
  ldd "$BIN" | grep 'not found' >&2
  exit 1
fi
echo "glibc highest symbol: $(objdump -T "$BIN" | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -1)"

STATIC_SRC="$BUILD/web-ui/build/client"
[ -d "$STATIC_SRC" ] || { echo "error: web-ui/build/client missing (run pnpm build:android or pnpm build first)" >&2; exit 1; }
STATIC_N="$(find "$STATIC_SRC" -type f | wc -l)"
echo "static files: $STATIC_N"

# LICENSE 位置：workspace 优先，仓库根兜底（终端的 LICENSE 在仓库根）
LICENSE_SRC=""
for cand in "$WS/LICENSE" "$REPO_DIR/LICENSE"; do
  if [ -f "$cand" ]; then LICENSE_SRC="$cand"; break; fi
done
[ -n "$LICENSE_SRC" ] || { echo "error: LICENSE not found" >&2; exit 1; }

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

# ---------- deb ----------
echo "== 4) build deb =="
ROOT="$STAGE/$PKG"
mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/bin" "$ROOT/usr/share/longwave/static" \
         "$ROOT/usr/share/doc/$PKG" "$ROOT/usr/share/applications"
install -m 0755 "$BIN" "$ROOT/usr/bin/longwave-server"
install -m 0755 "$SCRIPT_DIR/linux/longwave.sh" "$ROOT/usr/bin/longwave"
sed -i 's/\r$//' "$ROOT/usr/bin/longwave"   # Windows 工作区可能带 CRLF，Linux 侧必须 LF
cp -r "$STATIC_SRC/." "$ROOT/usr/share/longwave/static/"
install -m 0644 "$REPO_DIR/README.md" "$ROOT/usr/share/doc/$PKG/README.md"
install -m 0644 "$LICENSE_SRC" "$ROOT/usr/share/doc/$PKG/copyright"
# 文档 CRLF→LF（仓库 Windows 工作区可能带 CRLF，包内文档统一 LF——大肥鱼复核 nit）
sed -i 's/\r$//' "$ROOT/usr/share/doc/$PKG/README.md" "$ROOT/usr/share/doc/$PKG/copyright"
install -m 0644 "$SCRIPT_DIR/linux/longwave.desktop" "$ROOT/usr/share/applications/longwave.desktop"
sed -i 's/\r$//' "$ROOT/usr/share/applications/longwave.desktop"

cat > "$ROOT/DEBIAN/control" <<EOF
Package: $PKG
Version: $VER
Section: net
Priority: optional
Architecture: $ARCH
Maintainer: cn451000 <cn451000@users.noreply.github.com>
Homepage: https://longwave.buliugu.asia
Depends: libc6 (>= 2.34), libgcc-s1
Description: Longwave Terminal - local AI chat client
 Longwave is a self-contained AI chat terminal: a local Rust server
 serves a bundled web UI (sessions, streaming chat, station sync).
 The \`longwave\` command starts the server and opens the system browser.
 Data lives under ~/.local/share/longwave (config under ~/.config/longwave).
EOF

( cd "$ROOT" && find usr -type f -exec md5sum {} + | sort -k2 > DEBIAN/md5sums )

mkdir -p "$OUT_DIR"
DEB="$OUT_DIR/${PKG}_${VER}_${ARCH}.deb"
rm -f "$DEB"
dpkg-deb --build --root-owner-group "$ROOT" "$DEB"
dpkg-deb -f "$DEB" Package Version Architecture Maintainer Homepage

# ---------- tar.gz 便携包 ----------
echo "== 5) build portable tar.gz =="
TROOT="$STAGE/portable"
mkdir -p "$TROOT/usr/bin" "$TROOT/usr/share/longwave/static" "$TROOT/usr/share/doc/$PKG"
install -m 0755 "$BIN" "$TROOT/usr/bin/longwave-server"
install -m 0755 "$SCRIPT_DIR/linux/longwave.sh" "$TROOT/usr/bin/longwave"
sed -i 's/\r$//' "$TROOT/usr/bin/longwave"
cp -r "$STATIC_SRC/." "$TROOT/usr/share/longwave/static/"
install -m 0644 "$REPO_DIR/README.md" "$TROOT/usr/share/doc/$PKG/README.md"
install -m 0644 "$LICENSE_SRC" "$TROOT/usr/share/doc/$PKG/copyright"
sed -i 's/\r$//' "$TROOT/usr/share/doc/$PKG/README.md" "$TROOT/usr/share/doc/$PKG/copyright"
TAR="$OUT_DIR/Longwave-${VER}-linux-${LINUX_ARCH}.tar.gz"
rm -f "$TAR"
tar -czf "$TAR" -C "$TROOT" usr

# ---------- verify ----------
echo "== 6) verify: unpack deb, boot server, probe API =="
TMPV="$(mktemp -d)"
dpkg-deb -x "$DEB" "$TMPV"
mkdir -p "$TMPV/data/files"
TEST_PORT=39399
"$TMPV/usr/bin/longwave-server" \
  --static-root "$TMPV/usr/share/longwave/static" \
  --settings "$TMPV/data/settings.json" \
  --db "$TMPV/data/longwave.db" \
  --files-dir "$TMPV/data/files" \
  --port="$TEST_PORT" > "$TMPV/server.log" 2>&1 &
SPID=$!
ok=0
for i in $(seq 1 100); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$TEST_PORT") 2>/dev/null; then exec 3>&-; ok=1; break; fi
  sleep 0.1
done
if [ "$ok" != "1" ]; then
  echo "error: test server did not come up" >&2
  cat "$TMPV/server.log" >&2
  kill -9 "$SPID" 2>/dev/null || true
  rm -rf "$TMPV"
  exit 1
fi
echo "server up on :$TEST_PORT (handshake: $(grep -m1 'LONGWAVE_PORT' "$TMPV/server.log" || echo '<none>'))"
if command -v curl >/dev/null 2>&1; then
  echo "sync/status: $(curl -s --max-time 5 "http://127.0.0.1:$TEST_PORT/api/sync/status")"
  echo "SPA index:   HTTP $(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://127.0.0.1:$TEST_PORT/")"
  echo "SSE head:    $(curl -s --max-time 3 -N "http://127.0.0.1:$TEST_PORT/api/events" | head -c 120)"
fi
# launcher 静态资源解析自检（deb 布局）
"$TMPV/usr/bin/longwave" status || true
kill -INT "$SPID" 2>/dev/null || true
wait "$SPID" 2>/dev/null || true
rm -rf "$TMPV"

# ---------- sidecars ----------
echo "== 7) sha256 sidecars =="
( cd "$OUT_DIR" && sha256sum "$(basename "$DEB")" > "$(basename "$DEB").sha256" && sha256sum "$(basename "$TAR")" > "$(basename "$TAR").sha256" )
ls -la "$DEB" "$TAR"
cat "$DEB.sha256" "$TAR.sha256"
echo "== DONE =="
