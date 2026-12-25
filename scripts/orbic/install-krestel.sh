#!/usr/bin/env bash
# Project Krestel — Orbic RC400L install script.
#
# Run this on the Orbic (as root) after pushing the kresteld binary.
# It sets up directories, permissions, the init service, and starts the daemon.
#
# Usage (on the Orbic):
#   bash install-krestel.sh [--binary /path/to/kresteld] [--db /data/krestel/krestel.db] [--port 8080]
#
# Honest limit: this assumes you've already rooted the device and built the ARMv7 binary.
# It does not root the device or cross-compile for you.

set -euo pipefail

BINARY="/data/local/tmp/kresteld"
DB_PATH="/data/krestel/krestel.db"
HTTP_PORT="8080"
DAEMON_USER="root"

while [ $# -gt 0 ]; do
  case "$1" in
    --binary) BINARY="$2"; shift 2 ;;
    --db) DB_PATH="$2"; shift 2 ;;
    --port) HTTP_PORT="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

echo "== Project Krestel install for Orbic RC400L =="

# Verify we're root
if [ "$(id -u)" -ne 0 ]; then
  echo "ERROR: must run as root" >&2
  exit 1
fi

# Verify binary exists
if [ ! -x "$BINARY" ]; then
  echo "ERROR: binary not found or not executable: $BINARY" >&2
  exit 1
fi

# Create directories
mkdir -p "$(dirname "$DB_PATH")"
mkdir -p /var/log/krestel
mkdir -p /etc/krestel

# Write daemon config
cat > /etc/krestel/kresteld.conf <<EOF
# Project Krestel daemon configuration
device=/dev/ttyACM0
db=$DB_PATH
http=: $HTTP_PORT
stealth_mode=false
auto_bookmarks=false
cell_enabled=true
wifi_enabled=true
subghz_enabled=true
ble_enabled=true
location_mode=manual_labels_only
EOF

echo "Config written to /etc/krestel/kresteld.conf"

# Install init script
cat > /etc/init.d/kresteld <<'INITEOF'
#!/bin/sh
### BEGIN INIT INFO
# Provides:          kresteld
# Required-Start:    $network $local_fs
# Required-Stop:     $local_fs
# Default-Start:     2 3 4 5
# Default-Stop:      0 1 6
# Short-Description: Project Krestel RF sensor daemon
# Description:       Passive RF situational-awareness daemon for Orbic RC400L
### END INIT INFO

DAEMON=/data/local/tmp/kresteld
CONFIG=/etc/krestel/kresteld.conf
PIDFILE=/var/run/kresteld.pid
LOGFILE=/var/log/krestel/kresteld.log

case "$1" in
  start)
    echo "Starting kresteld..."
    start-stop-daemon --start --background --make-pidfile --pidfile "$PIDFILE" \
      --exec "$DAEMON" -- --config "$CONFIG" >> "$LOGFILE" 2>&1
    ;;
  stop)
    echo "Stopping kresteld..."
    start-stop-daemon --stop --pidfile "$PIDFILE" --retry 5
    rm -f "$PIDFILE"
    ;;
  restart)
    "$0" stop
    sleep 1
    "$0" start
    ;;
  status)
    if [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null; then
      echo "kresteld is running (pid $(cat "$PIDFILE"))"
    else
      echo "kresteld is not running"
    fi
    ;;
  *)
    echo "Usage: $0 {start|stop|restart|status}"
    exit 1
    ;;
esac
INITEOF

chmod +x /etc/init.d/kresteld

echo "Init script installed at /etc/init.d/kresteld"

# Enable USB host mode if possible (best-effort, path varies by kernel)
if [ -w /sys/class/usb_role/usb0/role ]; then
  echo host > /sys/class/usb_role/usb0/role
  echo "USB host mode enabled"
else
  echo "WARNING: could not set USB host mode at /sys/class/usb_role/usb0/role"
  echo "Set it manually before running kresteld, or add to boot scripts."
fi

# Start the daemon
/etc/init.d/kresteld start

echo ""
echo "== Install complete =="
echo "Binary:  $BINARY"
echo "DB:      $DB_PATH"
echo "HTTP:    :$HTTP_PORT"
echo "Config:  /etc/krestel/kresteld.conf"
echo ""
echo "Check status:   /etc/init.d/kresteld status"
echo "View logs:      tail -f /var/log/krestel/kresteld.log"
echo "Dashboard:      http://<orbic-ip>:$HTTP_PORT"
echo ""
echo "Next: flash krestel-rf firmware to the ESP32-S3 and connect it via USB."
