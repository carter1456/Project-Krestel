# Project Krestel — Receive-Only Security Lockdowns

Project Krestel is meant to be a pocket **listener**: it hears cell towers, Wi-Fi, Bluetooth, and Sub-GHz remotes/sensors, and never transmits, jams, spoofs, or disconnects anything. Because the hardware has several radios and a programmable chip, it is fair to ask: *could someone flip this into an attack gadget, like a Flipper Zero?*

This document explains the locks we added, what they really stop, and what they honestly cannot stop.

> Short version: the firmware now refuses to build if anyone tries to switch off "listen only", the Sub-GHz radio driver blocks every path that could make the chip transmit (including sneaky register settings), Bluetooth is hard-wired to passive listening, the USB link only sends data out, and an audit script checks all of this before a release. None of this removes any detection feature.

---

## 1. What the firmware lockdowns DO stop

| Lock | Where | What it prevents |
| :--- | :--- | :--- |
| **Non-overridable build lock** | `firmware/krestel-rf/include/krestel/rx_lock.h` | Building with the lock turned off. Passing `-DKRESTEL_RX_ONLY_LOCK=0`, or trying to turn on Sub-GHz transmit, BLE advertising, or a serial command interface, stops the compile with an `#error`. Verified with PlatformIO: each of those flags makes the ESP32-S3 build fail. |
| **Sub-GHz command lock** | `cc1101_rx_guard.h` | The CC1101 radio chip is only ever told to receive, idle, calibrate, reset, or read. Transmit commands (`STX` 0x35, `SFSTXON` 0x31), clearing the transmit buffer (`SFTX` 0x3B), writing the transmit buffer (`TXFIFO` 0x3F/0x7F), writing the power table (`PATABLE` 0x3E/0x7E), and the unused wake-on-radio strobes (`SWOR`, `SWORRST`) are refused. |
| **Sub-GHz settings lock (new)** | `cc1101_rx_guard.h` | Even allowed registers can hold dangerous *values*. The guard now checks values too: **MCSM1** (0x17) may not tell the chip to jump to TX or FSTXON after receiving or sending (RXOFF_MODE / TXOFF_MODE bits 3:2 and 1:0 may only be 00 = IDLE or 11 = RX); **PKTCTRL0** (0x08) may not select "Random TX mode" (PKT_FORMAT = 10); **FREND0** (0x22, transmit power index) writes are refused; production **test registers** 0x29–0x2E only accept the exact receive-calibration values the firmware uses. Multi-register "burst" writes to settings are refused entirely, so a blocked register can't be reached sideways. |
| **One guarded door to the radio** | `src/hal/cc1101_driver.cpp` | Every SPI message to the CC1101 goes through a single function, `spi_guarded()`, which asks the lock gate first. A refused message never reaches the chip. The driver has no transmit, carrier, replay, or power-amplifier function, not even unused ones. |
| **Tamper / fault alarm** | driver + `main.cpp` | Every refused radio operation bumps `lock_violation_count` and sends a **red** `rx_lock_violation` event naming the blocked command, so silent tampering shows up in the timeline. |
| **Bluetooth passive-only** | `src/hal/ble_scanner.cpp` | `setActiveScan(false)` is a hard-coded literal, not a setting. There is no advertising, no GATT server, no connecting, and no writing to other devices. |
| **One-way USB link** | `src/main.cpp` | The USB serial connection only sends telemetry out. There is no command parser. Any bytes sent *to* the sensor are read and thrown away without changing anything, and counted as `inbound_bytes_ignored` in heartbeats so you can see if something tried to talk to it. |
| **Lock "ID card" the host can check** | boot event + heartbeats | At boot the sensor sends an `rx_lock_manifest` status event, and every heartbeat repeats: `"rx_lock": true, "serial_rx_disabled": true, "ble_active_scan": false, "subghz_tx_compiled": false` (plus counters). The Orbic daemon and dashboard can warn if an attached sensor does **not** report a locked build. These are new optional fields, so the NDJSON format stays v1.0. |
| **Audit script** | `scripts/audit-rx-only.sh` | Scans the firmware source for transmit, replay, BLE advertising/connection, serial-command, and Wi-Fi injection code. Given compiled files, it also checks object files with `nm` and the final firmware image with `objdump` for calls into forbidden Bluetooth functions. It exits non-zero with a clear reason if it finds anything. Intended to run in CI before every release. |

These locks stop: programming mistakes, a flipped setting, someone sending commands over USB hoping the sensor obeys, accidental transmission, and casual edits that try to turn the firmware into an attacker tool. They also make silent tampering visible.

---

## 2. What software alone CANNOT stop (honest limits)

If someone **steals the device, opens the case, and uses a physical programmer to erase the chip and flash completely different firmware**, no code that was on the chip can stop that. The new firmware would simply not contain our locks. Software locks protect *our* firmware from being misused or quietly altered; they do not protect against someone replacing it.

Optional **hardware** locks can make replacement much harder:

* **ESP32-S3 Secure Boot v2:** the chip only starts firmware signed with your private key.
* **Flash Encryption:** the stored firmware is encrypted, which makes reading or patching it harder.
* **Disabling ROM download mode and USB-JTAG:** removes the easy paths for reflashing or debugging over USB.
* **Signed updates only**, delivered by the Orbic daemon, instead of ad-hoc USB flashing.
* **No external transmit amplifier** in the hardware design; the CC1101 module is used as sold.
* **Potting or tamper-evident tape/seals** on the enclosure so opening it is noticeable.

**Tradeoffs:** eFuses are one-way. Once Secure Boot or download-mode disabling is burned in, *you* also can't casually reflash your own development builds, and losing the signing key can brick the board. So these should only be enabled by hand on a finished unit, after backing up keys and testing signed updates — never automatically by a script. The optional `esp32s3-locked` PlatformIO profile only changes compiler settings (release build, no debug logging, stripped symbols); it never burns eFuses.

Also note: the "lock ID card" in heartbeats is a useful check, not proof. Replaced firmware could lie about it. Treat a *missing* or *unlocked* report as a warning sign, and rely on hardware locks if physical theft is a concern.

---

## 3. Orbic RC400L (`kresteld`) lockdown rules for the next build

The daemon isn't built yet. When it is, it should follow these rules:

1. **Least privilege:** run as a dedicated non-root user where possible, with only the device access it needs (`/dev/diag`, the monitor interface, `/dev/ttyACM0`, framebuffer, its data folders).
2. **No packet injection:** do not link or permit `pcap_inject` / `pcap_sendpacket`, and do not ship injection or deauth tools.
3. **Passive-only capture:** `mon0` stays in monitor mode and never associates with networks.
4. **Separation:** the management Wi-Fi access point (for the dashboard) stays isolated from the sniffing interface.
5. **Manual opt-in only:** any future active check (for example, inspecting a captive portal) must be separately authorized and started by hand each time, never automatic.
6. **Read-only dashboard:** read-only by default, strict Content Security Policy, all captured names escaped, downloads served as attachments.
7. **Sensor lock check:** read the ESP32 `rx_lock_manifest` and heartbeat lock fields; flag the sensor as degraded if they are missing or show an unlocked build.
8. **Signed builds and CI:** release builds are signed, and `scripts/audit-rx-only.sh` runs in GitHub CI (on sources and compiled firmware) before every release.

---

## 4. No loss of detection functionality

| Radio | Still does | Lockdown impact |
| :--- | :--- | :--- |
| **Cell** (Orbic `/dev/diag`) | Passive diagnostic capture, single-indicator early warnings, cell/TAC tracking | None. Nothing in this pass touches cellular acquisition; daemon rules above keep it read-only. |
| **Wi-Fi** (`mon0`) | Passive beacon/probe/deauth/disassociation observation, channel coverage and gap accounting | None. Injection helpers are banned; passive capture is unchanged. |
| **BLE** (ESP32-S3) | Passive advertisement scanning, unknown/persistent/rotation/ad-rate observations | None. Passive scanning already received everything it reports; active scanning only adds scan-request transmissions and is not needed. |
| **Sub-GHz** (CC1101) | Sequential 315 / 433.92 / 868 / 915 MHz sweeps, RSSI sampling, OOK edge timing, adaptive noise floor, coverage/gap events | None. Every register value the driver writes was checked against the new value rules and is allowed; unit tests verify this. |

Side improvement: heartbeats previously tried to store 23 measurements in a 20-slot event, so the last few fields (`ble_tracked`, `ble_queue_dropped`, `receive_only`) were silently dropped. The capacity is now 40, so every heartbeat field, plus the new lock fields, is included.

---

## 5. Verification status

* Portable core + unit tests: `g++ -std=c++17 -Wall -Wextra -Werror -O2` and AddressSanitizer/UndefinedBehaviorSanitizer builds pass, including new tests for the build lock, register-value rules, the violation counter, and lock fields in NDJSON.
* ESP32-S3 firmware: cross-compiled successfully with PlatformIO for both `esp32s3-supermini` and `esp32s3-locked`. Three older problems that had stopped it compiling were fixed (missing BLE scanner members, a NimBLE 1.4.x API name, and the framework forcing C++11). **Not yet run on a physical board.**
* `scripts/audit-rx-only.sh`: passes on the real firmware sources and compiled objects/images; fails on deliberately bad test files.
