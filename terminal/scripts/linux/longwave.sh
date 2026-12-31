#!/bin/bash
# Longwave 终端启动器（Linux / Debian 系）
#
# 用法：longwave [start|stop|restart|status|open]
#   start       启动本地服务（不带浏览器）
#   stop        停止服务（SIGINT 优雅关停，超时 SIGKILL 兜底）
#   restart     重启
#   status      查看运行状态
#   open        只打开系统浏览器（服务已自行启动时用）
#   （无参数）   start + open
#
# 环境变量：LONGWAVE_PORT 覆盖端口（默认 39321，与安卓/Windows 固定口一致，
#   保持浏览器 origin 稳定——localStorage 的语言/主题持久化依赖 origin 不变）。
#
# 数据布局（XDG）：
#   配置 ~/.config/longwave/settings.json
#   数据 ~/.local/share/longwave/{longwave.db,files/,longwave-server.log,*.pid}
#
# 二进制与静态资源解析（deb 与免安装 tar 同一份脚本）：
#   longwave-server：与本脚本同目录（deb /usr/bin，tar usr/bin）
#   static：脚本相对路径 ../share/longwave/static（两种布局都命中），兜底 /usr/share/longwave/static
set -eu

PORT="${LONGWAVE_PORT:-39321}"
SELF_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)"

CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/longwave"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/longwave"
PIDFILE="$DATA_DIR/longwave-server.pid"
LOGFILE="$DATA_DIR/longwave-server.log"

SERVER=""
for cand in "$SELF_DIR/longwave-server"; do
  if [ -x "$cand" ]; then SERVER="$cand"; break; fi
done
if [ -z "$SERVER" ]; then
  echo "longwave-server not found (expected next to the launcher)" >&2
  exit 1
fi

STATIC_DIR=""
for cand in "$SELF_DIR/../share/longwave/static" "$SELF_DIR/static" "/usr/share/longwave/static"; do
  if [ -d "$cand" ]; then STATIC_DIR="$cand"; break; fi
done
if [ -z "$STATIC_DIR" ]; then
  echo "longwave static assets not found" >&2
  exit 1
fi

port_alive() {
  (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null && exec 3>&- && return 0 || return 1
}

server_pid() {
  if [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null; then
    cat "$PIDFILE"
  fi
}

wait_port() {
  local i=0
  while [ "$i" -lt 100 ]; do
    if port_alive; then return 0; fi
    sleep 0.1
    i=$((i + 1))
  done
  return 1
}

open_browser() {
  if command -v xdg-open >/dev/null 2>&1; then
    xdg-open "http://127.0.0.1:$PORT" >/dev/null 2>&1 || true
  else
    echo "open http://127.0.0.1:$PORT in your browser"
  fi
}

do_start() {
  local pid
  pid="$(server_pid)"
  if [ -n "$pid" ]; then
    echo "longwave server already running (pid $pid, port $PORT)"
    return 0
  fi
  if port_alive; then
    echo "port $PORT is in use by another process; set LONGWAVE_PORT to override" >&2
    return 1
  fi
  mkdir -p "$CONFIG_DIR" "$DATA_DIR/files"
  nohup "$SERVER" \
    --static-root "$STATIC_DIR" \
    --settings "$CONFIG_DIR/settings.json" \
    --db "$DATA_DIR/longwave.db" \
    --files-dir "$DATA_DIR/files" \
    --port="$PORT" \
    >>"$LOGFILE" 2>&1 &
  echo $! >"$PIDFILE"
  if ! wait_port; then
    echo "server failed to start; see $LOGFILE" >&2
    rm -f "$PIDFILE"
    tail -5 "$LOGFILE" >&2 || true
    return 1
  fi
  echo "longwave server started (pid $(cat "$PIDFILE"), port $PORT)"
}

do_stop() {
  local pid i=0
  pid="$(server_pid)"
  if [ -z "$pid" ]; then
    echo "longwave server is not running"
    rm -f "$PIDFILE"
    return 0
  fi
  kill -INT "$pid" 2>/dev/null || true
  while [ "$i" -lt 50 ] && kill -0 "$pid" 2>/dev/null; do
    sleep 0.1
    i=$((i + 1))
  done
  if kill -0 "$pid" 2>/dev/null; then
    kill -9 "$pid" 2>/dev/null || true
  fi
  rm -f "$PIDFILE"
  echo "longwave server stopped"
}

do_status() {
  local pid
  pid="$(server_pid)"
  if [ -n "$pid" ]; then
    echo "running (pid $pid, port $PORT)"
  else
    echo "stopped"
  fi
}

case "${1:-start-open}" in
  start) do_start ;;
  stop) do_stop ;;
  restart) do_stop; do_start ;;
  status) do_status ;;
  open) open_browser ;;
  start-open) do_start && open_browser ;;
  *)
    echo "usage: longwave [start|stop|restart|status|open]" >&2
    exit 2
    ;;
esac
