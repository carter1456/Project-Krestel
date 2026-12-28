# Orbic Speed RC400L bring-up kit

Shell tools for putting **Project Krestel** on a rooted **Verizon Orbic Speed
(RC400L)** hotspot. Nothing in this folder has been run on a real RC400L yet.
The daemon, FIFO/PTY bench loop, and dashboard have only been tested on the
development machine with **simulated** sensor data.

| File | Purpose |
| :--- | :--- |
| probe-rc400l.sh | Read-only inventory of the hotspot (CPU, RAM, flash, /dev/diag, USB, Wi-Fi, modules, init). Changes nothing. |
| build-armv7.sh | Reports whether an ARMv7 Rust target and linker exist, and builds kresteld when they do. |
| kresteld.init | start/stop/restart/status wrapper for BusyBox/sysvinit-style embedded Linux. |

## 1. Probe the hotspot (read-only)

From the computer, with the rooted RC400L connected:

    adb devices
    adb push scripts/orbic/probe-rc400l.sh /tmp/
    adb shell sh /tmp/probe-rc400l.sh --json

Or over SSH:

    ssh root@192.168.1.1 'sh -s -- --json' < scripts/orbic/probe-rc400l.sh

Save the report. It tells you the architecture, whether /dev/diag exists
and is readable, whether another process already holds the exclusive DIAG
device, the USB role state exposed by sysfs, which ttyACM/ttyUSB devices appear
when the ESP32-S3 is plugged in, whether monitor-mode Wi-Fi is advertised, which
SQLite shared library is present, and which common ARM dynamic linkers exist.
The probe is read-only; it does not open /dev/diag or change USB roles.

## 2. Build kresteld for ARMv7

    scripts/orbic/build-armv7.sh --check

On this development machine the check reported: rustup missing, only the
x86_64-unknown-linux-gnu standard library installed, and no
arm-linux-gnueabihf-gcc / musl cross linker. So no ARMv7 binary exists yet.

When the toolchain is installed:

    sudo apt-get install gcc-arm-linux-gnueabihf
    rustup target add armv7-unknown-linux-musleabihf
    scripts/orbic/build-armv7.sh

SQLite note for MDM9207 / Linux 3.18.x: kresteld links the device's
libsqlite3.so.0 dynamically. Confirm the probe lists libsqlite3. If it does not,
either ship libsqlite3.so.0 next to the binary (LD_LIBRARY_PATH) or build a
static libsqlite3.a for ARMv7 and set KRESTELD_SQLITE_LIB=sqlite3.

## 3. Copy and start

    adb push daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld /usr/bin/kresteld
    adb shell chmod 755 /usr/bin/kresteld
    adb push web /usr/share/krestel/web
    adb push scripts/orbic/kresteld.init /etc/init.d/kresteld
    adb shell chmod 755 /etc/init.d/kresteld
    adb shell 'stty -F /dev/ttyACM0 115200 raw -echo; /etc/init.d/kresteld start; /etc/init.d/kresteld status'

The serial device is opened **read-only**. kresteld never writes to krestel-rf.

## 4. Look at live data

Forward the dashboard port, then open http://127.0.0.1:8787/ :

    adb forward tcp:8787 tcp:8787

From a shell on the hotspot (needs curl) or through the forwarded port:

    scripts/krestel-ctl.sh health
    scripts/krestel-ctl.sh tail
    scripts/krestel-ctl.sh locks

Until the ESP32-S3 firmware is flashed and connected, there will be no real
sensor lines. A missing /dev/ttyACM0 is reported as input state "waiting" and
kresteld keeps retrying.
