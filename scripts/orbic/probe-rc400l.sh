#!/bin/sh
# Project Krestel — read-only probe for a rooted Orbic Speed RC400L (Verizon).
#
# Run ON the hotspot, over adb shell or SSH:
#   adb push scripts/orbic/probe-rc400l.sh /tmp/ && adb shell sh /tmp/probe-rc400l.sh
#   ssh root@<orbic> 'sh -s' < scripts/orbic/probe-rc400l.sh
#
# Optional: --json adds a one-line JSON summary; --binary PATH inspects a candidate ELF.
#
# This script only READS. It does not install, mount, chmod, load modules, change
# USB roles, or write anywhere except stdout. Missing tools are reported, not errors.

json=0
binary=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --json)
      json=1
      shift
      ;;
    --binary)
      [ "$#" -ge 2 ] || { echo "ERROR: --binary needs a path" >&2; exit 2; }
      binary="$2"
      shift 2
      ;;
    *)
      echo "Usage: sh probe-rc400l.sh [--json] [--binary PATH]" >&2
      exit 2
      ;;
  esac
done

have() { command -v "$1" >/dev/null 2>&1; }

echo "Project Krestel RC400L probe (read-only)"
echo "date: $(date 2>/dev/null)"

echo
echo "== system =="
echo "uname: $(uname -a 2>/dev/null)"
arch="$(uname -m 2>/dev/null)"
echo "arch: $arch"
word_bits="unknown"
if have getconf; then
  word_bits="$(getconf LONG_BIT 2>/dev/null || echo unknown)"
  echo "userspace word size: $word_bits"
fi
cpu_features=""
if [ -r /proc/cpuinfo ]; then
  grep -E '^(model name|Processor|Hardware|CPU architecture|CPU part)' /proc/cpuinfo 2>/dev/null | sort | uniq -c | sed 's/^/cpuinfo: /'
  cpu_features="$(grep -m 1 '^Features' /proc/cpuinfo 2>/dev/null | sed 's/^[^:]*:[[:space:]]*//')"
  [ -n "$cpu_features" ] && echo "cpu features: $cpu_features"
fi
if have getprop; then
  echo "ro.product.model: $(getprop ro.product.model 2>/dev/null)"
  echo "ro.build.version.release: $(getprop ro.build.version.release 2>/dev/null)"
fi

echo
echo "== memory and storage =="
if have free; then free 2>/dev/null | sed 's/^/  /'; else grep -E 'MemTotal|MemAvailable' /proc/meminfo 2>/dev/null | sed 's/^/  /'; fi
df -h 2>/dev/null | sed 's/^/  /' || df 2>/dev/null | sed 's/^/  /'

echo
echo "== Qualcomm diagnostic device =="
diag=0
if [ -e /dev/diag ]; then
  diag=1
  ls -l /dev/diag 2>/dev/null | sed 's/^/  /'
  if [ -r /dev/diag ]; then echo "  /dev/diag readable by this user"; else echo "  /dev/diag NOT readable by this user"; fi
else
  echo "  /dev/diag not present"
fi

# The Qualcomm DIAG character device is exclusive on the RC400L. Report any
# process already holding it before Krestel attempts to open it.
diag_holders=""
diag_holder_state="unknown"
if have readlink && [ -d /proc ]; then
  diag_holder_state="none"
  for fd in /proc/[0-9]*/fd/*; do
    [ -e "$fd" ] || continue
    target="$(readlink "$fd" 2>/dev/null)"
    case "$target" in
      /dev/diag|"/dev/diag (deleted)")
        pid="${fd#/proc/}"
        pid="${pid%%/*}"
        comm="$(cat "/proc/$pid/comm" 2>/dev/null)"
        [ -n "$comm" ] || comm="unknown"
        diag_holders="${diag_holders}${diag_holders:+, }${pid}:${comm}"
        diag_holder_state="held"
        ;;
    esac
  done
fi
case "$diag_holder_state" in
  held) echo "  DIAG open handles: $diag_holders" ;;
  none) echo "  DIAG open handles: none detected" ;;
  *) echo "  DIAG open handles: unable to inspect /proc file descriptors" ;;
esac

echo
echo "== framebuffer =="
fb=0
if [ -e /dev/fb0 ]; then fb=1; ls -l /dev/fb0 2>/dev/null | sed 's/^/  /'; else echo "  /dev/fb0 not present"; fi

echo
echo "== USB =="
if [ -d /sys/bus/usb/devices ]; then
  for d in /sys/bus/usb/devices/*; do
    [ -f "$d/idVendor" ] || continue
    prod=""
    [ -r "$d/product" ] && prod="$(cat "$d/product" 2>/dev/null)"
    echo "  $(basename "$d") $(cat "$d/idVendor" 2>/dev/null):$(cat "$d/idProduct" 2>/dev/null) $prod"
  done
else
  echo "  /sys/bus/usb/devices not present"
fi
for f in /sys/class/android_usb/android0/state /sys/class/udc/*/state /sys/devices/platform/msm_hsusb/host_mode /sys/kernel/debug/msm_otg/mode /sys/class/usb_role/*/role; do
  [ -r "$f" ] && echo "  $f: $(cat "$f" 2>/dev/null)"
done
if have lsusb; then echo "  lsusb:"; lsusb 2>/dev/null | sed 's/^/    /'; else echo "  lsusb: not installed"; fi
echo "  USB-related platform drivers:"
ls /sys/bus/platform/drivers 2>/dev/null | grep -i -E 'ehci|ohci|xhci|usb|otg' | sed 's/^/    /'

echo
echo "== serial devices =="
serials="$(ls /dev/ttyACM* /dev/ttyUSB* 2>/dev/null | tr '\n' ' ')"
if [ -n "$serials" ]; then echo "  $serials"; else echo "  no /dev/ttyACM* or /dev/ttyUSB*"; fi

echo
echo "== network / Wi-Fi =="
ls /sys/class/net 2>/dev/null | sed 's/^/  iface: /'
if have iw; then
  echo "  iw dev:"
  iw dev 2>/dev/null | sed 's/^/    /'
  echo "  monitor mode support (from iw list):"
  iw list 2>/dev/null | grep -E -A 12 'Supported interface modes' | grep -E 'monitor|modes' | sed 's/^/    /'
else
  echo "  iw: not installed"
fi

echo
echo "== kernel modules =="
mods=""
if [ -r /proc/modules ]; then
  mods="$(cut -d ' ' -f 1 /proc/modules 2>/dev/null | tr '\n' ' ')"
  echo "  loaded: $mods"
else
  echo "  /proc/modules not readable"
fi
for m in mt7601u rt2800usb rt2x00usb rt73usb mt76x2u mt76x0u mt7612u mt7610u cdc_acm ftdi_sio ch341; do
  found=0
  echo " $mods " | grep -q " $m " && found=1
  if [ "$found" = "0" ]; then
    if find /lib/modules -name "$m.ko*" 2>/dev/null | grep -q .; then found=2; fi
  fi
  case "$found" in
    1) echo "  $m: loaded" ;;
    2) echo "  $m: present on disk, not loaded" ;;
    *) echo "  $m: not found" ;;
  esac
done

echo
echo "== userland =="
init=unknown
if [ -d /etc/init.d ] && ls /etc/init.d/ 2>/dev/null | grep -q .; then
  if [ -f /sbin/procd ] || [ -f /sbin/ubusd ] || have ubus; then echo "  init: procd (OpenWrt-style), /etc/init.d present"; init=procd
  else echo "  init: sysvinit-style /etc/init.d present"; init=sysvinit; fi
elif have busybox; then
  echo "  init: no /etc/init.d entries (BusyBox init or Android init likely)"
else
  echo "  init: no /etc/init.d entries"
fi
echo "  pid 1: $(cat /proc/1/comm 2>/dev/null)"
if have busybox; then echo "  busybox: $(busybox 2>&1 | head -1)"; fi
for t in sqlite3 curl stty python3 opkg iw start-stop-daemon update-rc.d ubus; do
  if have "$t"; then echo "  $t: yes"; else echo "  $t: no"; fi
done
[ -f /etc/rc.common ] && echo "  /etc/rc.common: present" || echo "  /etc/rc.common: absent"
[ -f /etc/rc.local ] && echo "  /etc/rc.local: present" || echo "  /etc/rc.local: absent"
sqlite_lib="no"
for f in /lib/libsqlite3.so* /usr/lib/libsqlite3.so* /usr/lib64/libsqlite3.so*; do
  [ -e "$f" ] && { sqlite_lib="$f"; break; }
done
echo "  libsqlite3: $sqlite_lib"

echo "  candidate dynamic linkers:"
for f in /lib/ld-musl-armhf.so.1 /lib/ld-musl-arm.so.1 /lib/ld-linux-armhf.so.3 /lib/ld-linux.so.3 /lib/ld-linux.so.2; do
  [ -e "$f" ] && echo "    $f"
done
echo "  id: $(id 2>/dev/null)"

if [ -n "$binary" ]; then
  echo
  echo "== candidate daemon ELF =="
  if [ -f "$binary" ]; then
    echo "  path: $binary"
    if have file; then file "$binary" | sed 's/^/  /'; fi
    if have readelf; then
      readelf -h "$binary" 2>/dev/null | grep -E 'Class:|Data:|Machine:|Flags:' | sed 's/^/  /'
      readelf -A "$binary" 2>/dev/null | grep -E 'Tag_CPU_arch:|Tag_ABI_VFP_args:|Tag_ABI_HardFP_use:' | sed 's/^/  /'
      if readelf -l "$binary" 2>/dev/null | grep -q 'INTERP'; then
        echo "  dynamic interpreter: present"
      else
        echo "  dynamic interpreter: absent (static ELF)"
      fi
    else
      echo "  readelf: unavailable; ELF attributes not inspected"
    fi
  else
    echo "  candidate binary not found"
  fi
fi

if [ "$json" = "1" ]; then
  echo
  printf '{"arch":"%s","word_bits":"%s","cpu_features":"%s","kernel":"%s","dev_diag":%s,"diag_readable":%s,"diag_holder_state":"%s","dev_fb0":%s,"serial_devices":"%s","sqlite_library":"%s","init":"%s"}\n' \
    "$arch" "$word_bits" "$cpu_features" "$(uname -r 2>/dev/null)" \
    "$( [ "$diag" = 1 ] && echo true || echo false )" \
    "$( [ -r /dev/diag ] && echo true || echo false )" \
    "$diag_holder_state" \
    "$( [ "$fb" = 1 ] && echo true || echo false )" \
    "$(echo "$serials" | sed 's/ *$//')" "$sqlite_lib" "$init"
fi
echo
echo "probe complete (nothing was modified)"
