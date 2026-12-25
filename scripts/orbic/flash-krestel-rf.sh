#!/usr/bin/env bash
# Project Krestel — Flash krestel-rf firmware to ESP32-S3.
#
# Run this on your host computer (not the Orbic).
# Requires PlatformIO installed and the ESP32-S3 connected via USB-UART.
#
# Usage:
#   bash flash-krestel-rf.sh [--port /dev/ttyUSB0] [--env esp32s3-supermini|esp32s3-locked]
#
# Honest limit: pin numbers and CC1101 constants are marked BENCH-VERIFY in the source.
# Measure your actual hardware before deploying to production.

set -euo pipefail

PORT="/dev/ttyUSB0"
ENV="esp32s3-supermini"

while [ $# -gt 0 ]; do
  case "$1" in
    --port) PORT="$2"; shift 2 ;;
    --env) ENV="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

echo "== Project Krestel firmware flasher =="
echo "Environment: $ENV"
echo "Port:        $PORT"

if ! command -v pio >/dev/null 2>&1; then
  echo "ERROR: PlatformIO (pio) not found. Install it first." >&2
  exit 1
fi

cd "$(dirname "$0")/../../firmware/krestel-rf"

echo "Building firmware ($ENV)..."
pio run -e "$ENV"

echo "Flashing to $PORT..."
pio run -e "$ENV" -t upload --upload-port "$PORT"

echo ""
echo "== Flash complete =="
echo "The ESP32-S3 is now running krestel-rf receive-only firmware."
echo "Connect it to the Orbic's USB hub — it will appear as /dev/ttyACM0."
echo "Start kresteld and it will begin receiving NDJSON events."
