# Orbic Speed RC400L bring-up kit

These scripts prepare a rooted **Verizon Orbic Speed RC400L** for Project Krestel. The exact RC400L firmware, board revision, USB topology, and RF performance have **not** been physically validated yet. The bench simulator is not evidence of live radio acquisition.

| File | Purpose |
| :--- | :--- |
| `probe-rc400l.sh` | Read-only inventory of CPU/userspace, DIAG ownership, USB role, serial devices, Wi-Fi monitor support, SQLite, and dynamic linkers. |
| `build-armv7.sh` | Checks for a Rust ARMv7 target and matching linker, then builds the daemon against a matching SQLite library. |
| `ci-build-armv7-musl.sh` | CI-only reproducible ARMv7 musl candidate build with a SHA3-verified, statically linked SQLite amalgamation. |
| `install-krestel.sh` | POSIX-shell installer for the daemon, dashboard, init service, and boot registration. |
| `kresteld.init` | Alternative start/stop/restart/status wrapper for manual installations. |

## 1. Probe the actual hotspot first

From a computer with the rooted RC400L connected:

```sh
adb devices
adb push scripts/orbic/probe-rc400l.sh /tmp/
adb shell sh /tmp/probe-rc400l.sh --json

# After copying a candidate binary, inspect its ELF ABI without executing it:
adb push kresteld /data/local/tmp/kresteld
adb shell sh /tmp/probe-rc400l.sh --json --binary /data/local/tmp/kresteld
```

Or over SSH:

```sh
ssh root@192.168.1.1 'sh -s -- --json' < scripts/orbic/probe-rc400l.sh
```

Save the complete report. In particular, record:

- `uname -m`, kernel version, candidate dynamic linker, and SQLite library.
- Whether `/dev/diag` exists, is readable, and is already held by another process.
- USB role information exposed by sysfs and the actual serial device node after connecting the ESP32.
- Whether the installed Wi-Fi driver advertises monitor mode.

The probe is read-only. It does not open `/dev/diag`, change USB roles, or load drivers. It also reports whether the detected init system has `start-stop-daemon`, `update-rc.d`, `/etc/rc.common`, or `/etc/rc.local` available for boot registration.

**Do not solder the internal USB hub until the exact RC400L board/firmware proves USB-host operation, VBUS sourcing, and ESP32 CDC enumeration.** The USB-C port's documented charging/data role does not prove it can host a USB peripheral. See [hardware validation](../../docs/hardware-validation.md).

## 2. Build for the userspace ABI you actually found

Run the toolchain check:

```sh
scripts/orbic/build-armv7.sh --check
```

Do not assume that every RC400L firmware image uses the same libc. Select the Rust target and cross-linker that match the probe output:

- For a self-contained build, use `armv7-unknown-linux-musleabihf` with a matching ARMv7 musl cross-linker. The resulting statically linked musl binary does not require musl to be installed on the device; it still requires a compatible ARMv7 hard-float CPU ABI and Linux kernel.
- For a dynamically linked build, match the exact device libc: musl uses `armv7-unknown-linux-musleabihf`; glibc uses `armv7-unknown-linux-gnueabihf`. Never pair a musl Rust target with a glibc linker.

The daemon uses SQLite FFI. Dynamic builds need a matching ARMv7 SQLite library. For a prebuilt static archive, use the explicit link settings:

```sh
KRESTELD_SQLITE_LINK_KIND=static \
KRESTELD_SQLITE_LIB=sqlite3 \
KRESTELD_SQLITE_LIB_DIR=/path/to/armv7/lib \
scripts/orbic/build-armv7.sh
```

The build helper checks that the selected archive or shared library exists and passes the chosen linker and SQLite settings to Cargo. The probe lists common on-device SQLite libraries and dynamic linkers. A host x86_64 SQLite library cannot satisfy the ARMv7 link.

CI also builds an `armv7-unknown-linux-musleabihf` candidate with a statically linked musl runtime and SQLite 3.55.0 amalgamation, then executes the daemon's replay path under QEMU on a Cortex-A7 CPU model and verifies that SQLite creates its database. The binary is uploaded as `kresteld-armv7-musl-candidate`. This catches 32-bit ARM compile/link and basic runtime/storage problems without depending on the device's libc or SQLite shared-library version. It is still not proof of RC400L execution, USB access, or hardware compatibility.

After building, retain the target triple, linker version, `file` / `readelf` output, and binary hash. A successful cross-build still does not prove the binary executes on the Orbic.

## 3. Install the daemon and dashboard

Copy the daemon, web assets, and installer to the device:

```sh
adb push daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld /data/local/tmp/kresteld
adb push web /usr/share/krestel/web
adb push scripts/orbic/install-krestel.sh /tmp/install-krestel.sh
```

Run the installer **as root** on the Orbic. Adjust the target triple path above if your probe selected a different ABI.

```sh
chmod 755 /data/local/tmp/kresteld
sh /tmp/install-krestel.sh \
  --binary /data/local/tmp/kresteld \
  --data-dir /data/krestel \
  --device /dev/ttyACM0 \
  --web-dir /usr/share/krestel/web \
  --port 8080 \
  --bind 127.0.0.1
```

The installer requires the dashboard's `index.html`, checks for `start-stop-daemon`, writes the service wrapper, and detects procd and generates a native `/etc/rc.common` service when present; otherwise it attempts boot registration through `update-rc.d`, SysV runlevel links, or `/etc/rc.local`. If none is available, it prints a warning: the service is installed and starts now, but automatic startup after reboot is **not configured**. Procd logs are available through `logread`; SysV logs are written to `/var/log/krestel/kresteld.log`.

The dashboard/API binds to loopback by default. Do not expose it to hotspot clients or a LAN until authentication is implemented.

## 4. Open the dashboard and check the service

Forward the installer port:

```sh
adb forward tcp:8080 tcp:8080
```

Open `http://127.0.0.1:8080/` on the computer. On the Orbic:

```sh
/etc/init.d/kresteld status
/etc/init.d/kresteld restart
```

The ESP32 input is opened read-only. A missing serial node is recorded as a waiting/disconnected state and the daemon retries; it does not prove that the USB host topology works.

## 5. Current acquisition limits

- The installed live path consumes NDJSON from the ESP32 serial interface. The Orbic USB-host connection is still an architecture gate.
- Native cellular DIAG ingestion is not implemented. The RC400L's `/dev/diag` interface is exclusive and Qualcomm DIAG setup commonly requires controlled `O_RDWR`/ioctl/log-mask operations. See [cellular acquisition design](../../docs/cellular-acquisition.md).
- Native Wi-Fi monitor-mode acquisition is not implemented or validated.
- No RF sensitivity, frequency calibration, BLE passive behavior, battery runtime, thermal, or long-run hardware results are claimed.

Use the labels in [hardware validation](../../docs/hardware-validation.md): implemented, host-tested, target-compiled, bench-validated, RC400L-validated, and field-validated are different levels of evidence.
