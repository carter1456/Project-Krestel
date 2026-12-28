#!/bin/sh
# Project Krestel — Orbic RC400L install script.
#
# Run on the Orbic (as root) after installing the ARMv7 kresteld binary and
# connecting the ESP32 serial sensor. This starts the daemon's implemented
# read-only NDJSON serial input mode; it does not enable native cellular/Wi-Fi
# acquisition or configure unsupported device interfaces.
#
# Usage:
#   sh install-krestel.sh [--binary PATH] [--data-dir DIR]
#       [--device PATH] [--web-dir DIR] [--port PORT] [--bind ADDRESS]
#
# The HTTP API binds to loopback by default. Do not expose it to the hotspot/LAN
# until authentication and remote-access controls are implemented.

set -eu

BINARY="/data/local/tmp/kresteld"
DATA_DIR="/data/krestel"
SERIAL_DEVICE="/dev/ttyACM0"
WEB_DIR="/usr/share/krestel/web"
HTTP_PORT="8080"
BIND_HOST="127.0.0.1"

while [ $# -gt 0 ]; do
  case "$1" in
    --binary) [ $# -ge 2 ] || { echo "Missing value for --binary" >&2; exit 2; }; BINARY="$2"; shift 2 ;;
    --data-dir) [ $# -ge 2 ] || { echo "Missing value for --data-dir" >&2; exit 2; }; DATA_DIR="$2"; shift 2 ;;
    --device) [ $# -ge 2 ] || { echo "Missing value for --device" >&2; exit 2; }; SERIAL_DEVICE="$2"; shift 2 ;;
    --web-dir) [ $# -ge 2 ] || { echo "Missing value for --web-dir" >&2; exit 2; }; WEB_DIR="$2"; shift 2 ;;
    --port) [ $# -ge 2 ] || { echo "Missing value for --port" >&2; exit 2; }; HTTP_PORT="$2"; shift 2 ;;
    --bind) [ $# -ge 2 ] || { echo "Missing value for --bind" >&2; exit 2; }; BIND_HOST="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

# Keep generated init-script assignments safe and predictable.
for value in "$BINARY" "$DATA_DIR" "$SERIAL_DEVICE" "$WEB_DIR" "$BIND_HOST"; do
  case "$value" in
    ""|*[!A-Za-z0-9_./:-]*) echo "Invalid path or bind value: $value" >&2; exit 2 ;;
  esac
done
case "$HTTP_PORT" in
  ''|*[!0-9]*) echo "Port must be numeric" >&2; exit 2 ;;
esac
if [ "$HTTP_PORT" -lt 1 ] || [ "$HTTP_PORT" -gt 65535 ]; then
  echo "Port must be between 1 and 65535" >&2
  exit 2
fi
case "$BIND_HOST" in
  127.0.0.1|localhost) ;;
  *)
    echo "ERROR: remote binding is disabled until API authentication is implemented" >&2
    echo "Use 127.0.0.1 and access the dashboard through ADB port forwarding from an authorized host." >&2
    exit 2
    ;;
esac
BIND_ADDR="$BIND_HOST:$HTTP_PORT"

echo "== Project Krestel install for Orbic RC400L =="

if [ "$(id -u)" -ne 0 ]; then
  echo "ERROR: must run as root" >&2
  exit 1
fi
if [ ! -x "$BINARY" ]; then
  echo "ERROR: binary not found or not executable: $BINARY" >&2
  exit 1
fi
if [ ! -f "$WEB_DIR/index.html" ]; then
  echo "ERROR: dashboard index.html not found in --web-dir: $WEB_DIR" >&2
  echo "Push the web/ directory to /usr/share/krestel/web before installing." >&2
  exit 1
fi

mkdir -p "$DATA_DIR" /var/log/krestel /etc/init.d

# The daemon accepts commands, not a --config file. Its SQLite database is
# created at DATA_DIR/index/krestel.sqlite by Store::open().
INIT_KIND="sysv"
if [ -f /etc/rc.common ] && { [ -x /sbin/procd ] || [ -x /sbin/ubusd ] || command -v ubus >/dev/null 2>&1; }; then
  INIT_KIND="procd"
fi

if [ "$INIT_KIND" = "procd" ]; then
  cat > /etc/init.d/kresteld <<PROCD_EOF
#!/bin/sh /etc/rc.common
START=99
STOP=10
USE_PROCD=1

DAEMON="$BINARY"
DATA_DIR="$DATA_DIR"
SERIAL_DEVICE="$SERIAL_DEVICE"
WEB_DIR="$WEB_DIR"
BIND_ADDR="$BIND_ADDR"

start_service() {
  procd_open_instance
  procd_set_param command "\$DAEMON" live --input-serial "\$SERIAL_DEVICE" --data-dir "\$DATA_DIR" --bind "\$BIND_ADDR" --web-dir "\$WEB_DIR"
  procd_set_param respawn 3600 5 5
  procd_set_param stdout 1
  procd_set_param stderr 1
  procd_close_instance
}
PROCD_EOF
else
  if ! command -v start-stop-daemon >/dev/null 2>&1; then
    echo "ERROR: start-stop-daemon is required by the SysV init script" >&2
    exit 1
  fi
  cat > /etc/init.d/kresteld <<INITEOF
#!/bin/sh
### BEGIN INIT INFO
# Provides:          kresteld
# Required-Start:    \$network \$local_fs
# Required-Stop:     \$local_fs
# Default-Start:     2 3 4 5
# Default-Stop:      0 1 6
# Short-Description: Project Krestel RF sensor daemon
### END INIT INFO

DAEMON="$BINARY"
DATA_DIR="$DATA_DIR"
SERIAL_DEVICE="$SERIAL_DEVICE"
WEB_DIR="$WEB_DIR"
BIND_ADDR="$BIND_ADDR"
PIDFILE=/var/run/kresteld.pid
LOGFILE=/var/log/krestel/kresteld.log

case "\$1" in
  start)
    echo "Starting kresteld in read-only serial mode..."
    start-stop-daemon --start --background --make-pidfile --pidfile "\$PIDFILE" \\
      --exec "\$DAEMON" -- live --input-serial "\$SERIAL_DEVICE" --data-dir "\$DATA_DIR" --bind "\$BIND_ADDR" --web-dir "\$WEB_DIR" >> "\$LOGFILE" 2>&1
    ;;
  stop)
    echo "Stopping kresteld..."
    start-stop-daemon --stop --pidfile "\$PIDFILE" --retry 5
    rm -f "\$PIDFILE"
    ;;
  restart)
    "\$0" stop
    sleep 1
    "\$0" start
    ;;
  status)
    if [ -f "\$PIDFILE" ] && kill -0 "\$(cat "\$PIDFILE")" 2>/dev/null; then
      echo "kresteld is running (pid \$(cat "\$PIDFILE"))"
    else
      echo "kresteld is not running"
    fi
    ;;
  *)
    echo "Usage: \$0 {start|stop|restart|status}"
    exit 1
    ;;
esac
INITEOF
fi

chmod +x /etc/init.d/kresteld

echo "Init script installed at /etc/init.d/kresteld"

BOOT_REGISTRATION="not configured"
if [ "$INIT_KIND" = "procd" ]; then
  if /etc/init.d/kresteld enable; then
    BOOT_REGISTRATION="enabled with procd"
  fi
else
  if command -v update-rc.d >/dev/null 2>&1; then
    if update-rc.d kresteld defaults; then
      BOOT_REGISTRATION="registered with update-rc.d"
    fi
  fi

  # Some RC400L firmware images do not ship update-rc.d. Use existing SysV
  # runlevel directories without modifying vendor init scripts.
  if [ "$BOOT_REGISTRATION" = "not configured" ]; then
    RUNLEVEL_LINKS=0
    for runlevel in 2 3 4 5; do
      for dir in "/etc/rc${runlevel}.d" "/etc/rc.d/rc${runlevel}.d"; do
        if [ -d "$dir" ] && ln -sf /etc/init.d/kresteld "$dir/S99kresteld"; then
          RUNLEVEL_LINKS=$((RUNLEVEL_LINKS + 1))
        fi
      done
    done
    for runlevel in 0 1 6; do
      for dir in "/etc/rc${runlevel}.d" "/etc/rc.d/rc${runlevel}.d"; do
        if [ -d "$dir" ]; then
          ln -sf /etc/init.d/kresteld "$dir/K01kresteld" || true
        fi
      done
    done
    if [ "$RUNLEVEL_LINKS" -gt 0 ]; then
      BOOT_REGISTRATION="registered with SysV runlevel links"
    fi
  fi

  # Last-resort fallback for images that execute /etc/rc.local.
  if [ "$BOOT_REGISTRATION" = "not configured" ] && [ -f /etc/rc.local ]; then
    if ! grep -Fq "/etc/init.d/kresteld start" /etc/rc.local; then
      tmp_rc_local="/etc/rc.local.krestel.tmp"
      awk '
        /^exit 0/ && !added { print "/etc/init.d/kresteld start"; added=1 }
        { print }
        END { if (!added) print "/etc/init.d/kresteld start" }
      ' /etc/rc.local > "$tmp_rc_local"
      cat "$tmp_rc_local" > /etc/rc.local
      rm -f "$tmp_rc_local"
      chmod +x /etc/rc.local
    fi
    BOOT_REGISTRATION="registered in /etc/rc.local"
  fi
fi

if [ "$BOOT_REGISTRATION" = "not configured" ]; then
  echo "WARNING: no supported boot-registration mechanism was found."
  echo "The service is installed and will start now, but it may not start after reboot."
else
  echo "Boot autostart: $BOOT_REGISTRATION"
fi
if [ ! -e "$SERIAL_DEVICE" ]; then
  echo "WARNING: serial device is not present yet: $SERIAL_DEVICE"
  echo "The live daemon will wait and retry when the device appears."
fi

/etc/init.d/kresteld start

echo ""
echo "== Install complete =="
echo "Binary:       $BINARY"
echo "Data dir:     $DATA_DIR"
echo "SQLite:       $DATA_DIR/index/krestel.sqlite"
echo "Serial input: $SERIAL_DEVICE (read-only)"
echo "HTTP bind:    $BIND_ADDR"
echo "Boot start:   $BOOT_REGISTRATION"
echo ""
echo "Check status: /etc/init.d/kresteld status"
if [ "$INIT_KIND" = "procd" ]; then
  echo "View logs:    logread | grep kresteld"
else
  echo "View logs:    tail -f /var/log/krestel/kresteld.log"
fi
echo "API:          http://$BIND_ADDR/api/v1/health"
echo ""
echo "Security: HTTP is loopback-only by default. Do not change --bind to a"
echo "network interface until remote API authentication is implemented."
