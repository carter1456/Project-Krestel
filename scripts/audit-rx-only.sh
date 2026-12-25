#!/usr/bin/env bash
# Project Krestel — receive-only lockdown audit.
#
# Usage:
#   scripts/audit-rx-only.sh [SOURCE_DIR_OR_FILE ...] [OBJECT_OR_ELF ...]
#
# With no arguments, audits <repo>/firmware and <repo>/daemon/kresteld/src.
#   * Directories are scanned for forbidden source patterns (C/C++ sources and headers).
#   * Relocatable object files (*.o) are checked with nm: any reference to a BLE
#     advertising / GATT server / client / connection symbol, or a defined symbol
#     whose name suggests transmit/replay/command handling, fails the audit.
#   * Linked executables (firmware.elf) are checked with objdump: a call from any
#     function of the krestel firmware (krestel::...) to a forbidden library
#     function fails. Library-internal references (e.g. NimBLE calling its own
#     advertising code, which the linker still includes) are ignored, because
#     they are not reachable from our code.
#
# Exit status: 0 = pass, 1 = lockdown violation found, 2 = usage / tool error.
#
# Honest limit: this is a guard against mistakes and casual edits in this source
# tree and its builds. It is not a defense against someone replacing the firmware
# on a chip they physically control. See docs/security-lockdowns.md.

set -u

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

fail_count=0
checked_sources=0
default_run=0
checked_binaries=0

violation() {
  fail_count=$((fail_count + 1))
  printf 'LOCKDOWN VIOLATION: %s\n' "$1"
}

# Files allowed to NAME the blocked CC1101 strobes/registers: the guard itself
# (the blocklist) and the unit tests (which prove the blocklist works).
is_guard_or_test() {
  case "$1" in
    */cc1101_rx_guard.h|cc1101_rx_guard.h|*/rx_lock.h|rx_lock.h|*/rx_lock.cpp|*/test/*|*/tests/*|*_test.cpp|*_test.c) return 0 ;;
  esac
  return 1
}

# Strip // and /* */ comments so documentation mentioning e.g. "replay" or
# "transmit" does not trip the audit. Keeps line structure for reporting.
strip_comments() {
  awk '
    BEGIN { inblock = 0 }
    {
      line = $0; out = ""
      i = 1; n = length(line)
      while (i <= n) {
        c = substr(line, i, 1); d = substr(line, i, 2)
        if (inblock) {
          if (d == "*/") { inblock = 0; i += 2 } else { i++ }
          continue
        }
        if (d == "/*") { inblock = 1; i += 2; continue }
        if (d == "//") break
        out = out c; i++
      }
      print out
    }' "$1"
}

check_pattern() {
  local file="$1" label="$2" regex="$3" ci="${4:-}"
  local hits
  if [ -n "$ci" ]; then
    hits="$(strip_comments "$file" | grep -n -i -E "$regex" || true)"
  else
    hits="$(strip_comments "$file" | grep -n -E "$regex" || true)"
  fi
  if [ -n "$hits" ]; then
    while IFS= read -r h; do
      violation "$file:$h  [$label]"
    done <<< "$hits"
  fi
}

audit_source() {
  local f="$1"
  checked_sources=$((checked_sources + 1))

  # CC1101 transmit strobes / TX FIFO / PA table (names allowed only in guard + tests)
  if ! is_guard_or_test "$f"; then
    check_pattern "$f" "CC1101 transmit strobe/FIFO/PATABLE reference" \
      '(^|[^A-Za-z0-9_])(CC1101_)?(STX|SFSTXON|SFTX|SWOR|SWORRST)([^A-Za-z0-9_]|$)|TXFIFO|PATABLE'
    check_pattern "$f" "CC1101 transmit header literal" \
      '(strobe|transfer|spi_guarded|write_reg)\w*\(\s*0x(35|31|3[bB]|3[cC]|38|3[eE]|7[eE]|3[fF]|7[fF])\b'
  fi

  # Transmit / replay / carrier helpers anywhere (including guard and tests)
  check_pattern "$f" "transmit/replay/carrier/PA helper" \
    '(^|[^A-Za-z0-9_])(transmit|transmitPacket|sendPacket|replay|replayBurst|startTransmit|txBurst|carrierWave|cwTest|setPA|setPaLevel|writePATable|setTxPower)\w*\s*\(' 'ci'

  # BLE active scanning / advertising / server / client / connection / writes
  check_pattern "$f" "BLE active scan enabled" 'setActiveScan\s*\(\s*(true|1|TRUE)\s*\)'
  check_pattern "$f" "BLE advertising/server/client/connection API" \
    'startAdvertising|getAdvertising|NimBLEAdvertising|BLEAdvertising|createServer|NimBLEServer|BLEServer|NimBLEClient|BLEClient|writeValue|createClient'

  # Inbound serial command handling
  check_pattern "$f" "inbound serial command handling" \
    'Serial\w*\s*\.\s*(readString|readStringUntil|readBytes|readBytesUntil|parseInt|parseFloat)|(^|[^A-Za-z0-9_])scanf|sscanf|cmd_handler|command_handler|handle_command|process_command|(^|[^A-Za-z0-9_:])(exec|execl|execlp|execv|execvp|system)\s*\('

  # Wi-Fi injection / deauth / active probing
  check_pattern "$f" "Wi-Fi injection / deauth helper" \
    'esp_wifi_80211_tx|pcap_inject|pcap_sendpacket|aireplay|deauth_tx|send_deauth|wifi_send_raw'

  # Build lock must not be disabled in source
  check_pattern "$f" "RX-only lock disabled in source" \
    'define\s+KRESTEL_RX_ONLY_LOCK\s+0|define\s+KRESTEL_ALLOW_(SUBGHZ_TX|BLE_TX|SERIAL_COMMANDS)\s+1'
}

audit_dir() {
  local d="$1" f
  while IFS= read -r f; do
    [ -z "$f" ] && continue
    audit_source "$f"
  done < <(find "$d" -type f \( -name '*.c' -o -name '*.cc' -o -name '*.cpp' -o -name '*.ino' \
             -o -name '*.h' -o -name '*.hpp' \) -not -path '*/.pio/*' -not -path '*/.piolibdeps/*' | sort)
}

pick_tool() {
  # pick_tool NAME FILE MODE -> a tool that can read FILE (host binutils first,
  # then any PlatformIO cross toolchain, e.g. xtensa-esp32s3-elf-nm).
  local name="$1" file="$2" mode="$3" t
  for t in "$(command -v "$name" 2>/dev/null || true)" "$HOME"/.platformio/packages/toolchain-*/bin/*-"$name"; do
    [ -n "$t" ] && [ -x "$t" ] || continue
    if [ "$mode" = "nm" ]; then
      "$t" "$file" >/dev/null 2>&1 && { printf '%s\n' "$t"; return; }
    else
      "$t" -d "$file" >/dev/null 2>&1 && { printf '%s\n' "$t"; return; }
    fi
  done
}

BLE_TX_SYMBOLS='startAdvertising|getAdvertising|NimBLEAdvertising|NimBLEServer|NimBLEClient|createServer|createClient|writeValue'
TX_NAME_SYMBOLS='transmit|sendPacket|sendpacket|replay|cmd_handler|command_handler|handle_command|deauth|inject|pcap'

audit_object() {
  local f="$1" nm_tool="$2" syms line
  checked_binaries=$((checked_binaries + 1))
  if ! syms="$("$nm_tool" -C "$f" 2>/dev/null)"; then violation "$f  [nm failed to read object]"; return; fi
  while IFS= read -r line; do
    [ -z "$line" ] && continue
    violation "$f  [object references forbidden BLE symbol] $line"
  done < <(printf '%s\n' "$syms" | grep -E "$BLE_TX_SYMBOLS" || true)
  while IFS= read -r line; do
    [ -z "$line" ] && continue
    violation "$f  [object defines suspicious transmit/command symbol] $line"
  done < <(printf '%s\n' "$syms" | grep -E '^[0-9a-fA-F]+ [TtWw] ' | grep -i -E "$TX_NAME_SYMBOLS" || true)
}

audit_executable() {
  local f="$1" od_tool="$2" line dis
  checked_binaries=$((checked_binaries + 1))
  if ! dis="$("$od_tool" -d -C "$f" 2>/dev/null)" || [ -z "$dis" ]; then
    violation "$f  [objdump failed to disassemble]"
    return
  fi
  while IFS= read -r line; do
    [ -z "$line" ] && continue
    violation "$f  [krestel firmware code calls forbidden function] $line"
  done < <(printf '%s\n' "$dis" | awk '
      /^[0-9a-f]+ <.*>:$/ { fn = $2; next }
      /call/ {
        if (fn ~ /^<krestel::/ &&
            $0 ~ /<(NimBLEDevice::startAdvertising|NimBLEDevice::getAdvertising|NimBLEAdvertising::|NimBLEServer::|NimBLEClient::|NimBLEDevice::createServer|NimBLEDevice::createClient)/) {
          print fn " " $0
        }
      }')
  while IFS= read -r line; do
    [ -z "$line" ] && continue
    violation "$f  [krestel firmware defines suspicious transmit/command symbol] $line"
  done < <(printf '%s\n' "$dis" | grep -E '^[0-9a-f]+ <krestel::' | grep -i -E "$TX_NAME_SYMBOLS" || true)
}


# ---------------------------------------------------------------------------
# Daemon source scan (Rust). Looks for process spawning, radio transmit /
# injection helpers, and any write-capable open of a serial/sensor device.
# Read-only HTTP socket writes, SQLite writes, and capture/log file appends are
# allowed and are not flagged.

daemon_sources_checked=0

audit_daemon_source() {
  local f="$1"
  daemon_sources_checked=$((daemon_sources_checked + 1))
  check_pattern "$f" "daemon spawns a process" 'Command::new|process::Command|libc::system|libc::exec'
  check_pattern "$f" "daemon transmit/injection helper" 'packet_inject|pcap_inject|pcap_sendpacket|aireplay|send_deauth|deauth_tx|esp_wifi_80211_tx|wifi_send_raw'
  check_pattern "$f" "daemon changes Wi-Fi interface mode for transmit" 'iwconfig.*mode|iw .*set .*monitor.*tx'
  check_pattern "$f" "daemon opens files for writing (sensor path risk)" '\.write\(true\)|\.write\( *true'
  check_pattern "$f" "daemon opens a device read-write" 'O_RDWR'
  # Any mention of a serial device path on a line that also opens for writing/appending.
  local hits
  hits="$(strip_comments "$f" | grep -n -E '/dev/(tty|pts)' | grep -E 'append\(true\)|create\(true\)|write' || true)"
  if [ -n "$hits" ]; then
    while IFS= read -r h; do violation "$f:$h  [daemon writes toward a serial device]"; done <<< "$hits"
  fi
}

audit_daemon_dir() {
  local d="$1" f
  while IFS= read -r f; do
    [ -z "$f" ] && continue
    audit_daemon_source "$f"
  done < <(find "$d" -type f -name '*.rs' -not -path '*/target/*' | sort)
}

default_run=0
if [ "$#" -eq 0 ]; then
  set -- "$root/firmware"
  default_run=1
fi

for arg in "$@"; do
  if [ -d "$arg" ]; then
    audit_dir "$arg"
    case "$arg" in *daemon/kresteld*|*daemon/kresteld/*) audit_daemon_dir "$arg" ;; esac
  elif [ -f "$arg" ]; then
    case "$arg" in
      *.rs) audit_daemon_source "$arg" ;;
      *.c|*.cc|*.cpp|*.ino|*.h|*.hpp) audit_source "$arg" ;;
      *)
        if ! readelf -h "$arg" >/dev/null 2>&1; then
          violation "$arg  [not a source file or ELF object]"
          continue
        fi
        type="$(readelf -h "$arg" | awk '/Type:/ {print $2}')"
        if [ "$type" = "REL" ]; then
          nm_tool="$(pick_tool nm "$arg" nm)"
          [ -z "$nm_tool" ] && { echo "error: nm not found" >&2; exit 2; }
          audit_object "$arg" "$nm_tool"
        else
          od_tool="$(pick_tool objdump "$arg" objdump)"
          [ -z "$od_tool" ] && { echo "error: objdump not found" >&2; exit 2; }
          audit_executable "$arg" "$od_tool"
        fi
        ;;
    esac
  else
    echo "error: no such file or directory: $arg" >&2
    exit 2
  fi
done

if [ "$default_run" = "1" ] && [ -d "$root/daemon/kresteld/src" ]; then
  audit_daemon_dir "$root/daemon/kresteld/src"
fi
checked_sources=$((checked_sources + daemon_sources_checked))

if [ "$fail_count" -gt 0 ]; then
  printf 'RX-ONLY AUDIT FAILED: %d violation(s) (sources checked: %d, binaries checked: %d)\n' \
    "$fail_count" "$checked_sources" "$checked_binaries"
  exit 1
fi
printf 'RX-ONLY AUDIT PASSED (sources checked: %d, binaries checked: %d)\n' \
  "$checked_sources" "$checked_binaries"
exit 0
