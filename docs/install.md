# Project Krestel — Full Install Guide (Orbic RC400L)

End-to-end instructions for turning a Verizon Orbic Speed (RC400L) pocket hotspot into a
receive-only Krestel RF sensor: rooting, hardware mods, software install, flashing, and validation.

> **Status:** Release candidate. Tested in simulation and bench bring-up. Not yet validated on a
> physical RC400L — the `BENCH-VERIFY` markers below need real hardware measurements.

---

## What you need

| Item | Notes |
|------|-------|
| Verizon Orbic Speed (RC400L) | Rooted, inactive SIM preferred |
| Internal USB test pads | D+, D-, GND behind the USB-C port |
| SL2.1A or FE1.1s micro USB 2.0 hub | Splits the single internal USB bus |
| Wi-Fi monitor dongle | MT7601U / RT5370 (2.4 GHz) or MT7612U / MT7610U (dual-band) |
| ESP32-S3 SuperMini + TI CC1101 module | Passive BLE + receive-only Sub-GHz |
| 3000 mAh Li-Ion + regulated 5V boost rail | With power-MUX / backfeed protection |
| 12 mm extended backplate | 3D-printed (`hardware/enclosure/`) |
| ST-Link or ESP32-S3 USB-UART | For flashing firmware |
| Host computer | Linux/macOS with git, Python 3, Rust, PlatformIO |

---

## Phase 1 — Root the Orbic RC400L

See [`docs/rooting-rc400l.md`](rooting-rc400l.md) for the rooting procedure. You need:

- ADB access to the hotspot
- Root shell (su) available
- Writable `/system` or `/data` for installing `kresteld`
- Ability to enable USB host/OTG mode

> Rooting is device-specific and can brick the unit. Back up `mtdblock7` (and any other partitions)
> before flashing anything. The `aboot` autoboot mod is optional and **irreversible** if done wrong.

---

## Phase 2 — Hardware mod

1. **Install the extended backplate** — print `hardware/enclosure/krestel-backplate-draft.stl` and fit the 12 mm deeper rear housing with brass standoffs.
2. **Tap the internal USB bus** — solder 30 AWG Kynar wire-wrap leads from the internal `D+`, `D-`, and `GND` test pads behind the USB-C receptacle to the SL2.1A / FE1.1s micro-hub PCB.
3. **Power routing** — force USB host (OTG) mode on boot. Isolate external charging `VBUS` from internal sensor 5V power via power-MUX / backfeed protection. Feed sensors from a **regulated 5V boost rail**, never raw battery voltage.
4. **Mount the radios:**
   - Wi-Fi dongle → Hub Port 1, antenna routed along bottom-right rim
   - ESP32-S3 + CC1101 → Hub Port 2 (`/dev/ttyACM0`), CC1101 antenna to SMA/U.FL
   - Ceramic/PCB BLE antenna along top edge, clear of battery and copper shielding
5. **RF shielding** — copper tape isolates sensor radios from the Qualcomm modem.

See [`docs/wiring.md`](wiring.md) for pinouts and [`hardware/power-budget.py`](power-budget.py) for the power calculator.

---

## Phase 3 — Software: build `kresteld` for ARMv7

On your host computer:

```bash
# Clone the repo
git clone https://github.com/carter1456/Project-Krestel.git
cd Project-Krestel

# Build the Rust daemon for ARMv7 Linux (Orbic RC400L target)
scripts/orbic/build-armv7.sh

# Output: daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld
```

The build produces a statically linked binary that runs on the Orbic's 3.18.x kernel without external dependencies (zero-crate design, SQLite via FFI to system libsqlite3).

---

## Phase 4 — Install on the Orbic

Push the binary and config to the hotspot:

```bash
# From your host, with adb connected to the rooted Orbic
adb push daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld /data/local/tmp/
adb shell "chmod +x /data/local/tmp/kresteld"

# Create config directory
adb shell "mkdir -p /data/krestel"

# Optional: set up as a service (see scripts/orbic/kresteld.init)
adb push scripts/orbic/kresteld.init /etc/init.d/kresteld
adb shell "chmod +x /etc/init.d/kresteld"
```

Run the daemon:

```bash
# On the Orbic shell (as root)
/data/local/tmp/kresteld --device /dev/ttyACM0 --db /data/krestel/krestel.db --http :8080
```

The dashboard becomes available at `http://192.168.1.1:8080` (or whatever IP the management AP assigns).

---

## Phase 5 — Flash `krestel-rf` to the ESP32-S3

```bash
cd firmware/krestel-rf

# Build for ESP32-S3 SuperMini
pio run -e esp32s3-supermini

# Flash (BENCH-VERIFY the correct serial port for your adapter)
pio run -e esp32s3-supermini -t upload --upload-port /dev/ttyUSB0

# Or production locked build
pio run -e esp32s3-locked -t upload --upload-port /dev/ttyUSB0
```

The firmware emits NDJSON events over USB-CDC to `/dev/ttyACM0` on the Orbic.

---

## Phase 6 — Validate end-to-end

On the Orbic:

```bash
# Check the probe script reports green across the board
scripts/orbic/probe-rc400l.sh

# Verify kresteld is running and accepting connections
curl http://127.0.0.1:8080/health

# Tail the live event stream
scripts/krestel-ctl.sh tail

# View incidents
scripts/krestel-ctl.sh incidents

# Check receive-only locks are intact
scripts/krestel-ctl.sh locks
```

Open the dashboard in a browser on the same network:

```
http://<orbic-ip>:8080
```

You should see the Overview screen with four radio cards (Cell, Wi-Fi, Sub-GHz, Bluetooth), urgency color bar, and incident timeline.

---

## Phase 7 — Field use

1. Power on the Orbic with the internal sensors connected.
2. `kresteld` starts automatically (if installed as a service) or run manually.
3. The 1.4" LCD shows the urgency banner and radio heartbeat pills.
4. Short press the power button to cycle LCD views.
5. Double-press to drop a Field Bookmark into the timeline.
6. 2–3s hold toggles the management AP + dashboard on/off.
7. Back home, connect to the management AP and open `:8080` to inspect incidents, export PCAP/QMDL slices, and mark false positives.

---

## BENCH-VERIFY checklist (do before field use)

- [ ] ESP32-S3 pin numbers match your actual wiring (GPIO12 SCK, GPIO13 MISO, GPIO11 MOSI, GPIO10 CSN, GPIO9 GDO0 — verify against your board)
- [ ] CC1101 26 MHz crystal frequency word is correct for your module
- [ ] RSSI offset (74 dB) calibrated against a known signal source
- [ ] Battery runtime measured with all four radios scanning (see `hardware/power-budget.py`)
- [ ] `/dev/diag` returns QMDL cellular messages on your specific RC400L firmware
- [ ] `/dev/fb0` framebuffer is accessible and shows the LCD correctly
- [ ] External Wi-Fi dongle supports monitor mode on the 3.18.x kernel
- [ ] USB hub enumerates all three devices (Wi-Fi, ESP32-S3, storage) simultaneously
- [ ] Simultaneous charging + USB host mode works without backfeed issues

---

## Uninstall / reset

```bash
# Stop the daemon
/etc/init.d/kresteld stop

# Remove binary and data
rm /data/local/tmp/kresteld
rm -rf /data/krestel

# Reflash stock firmware if needed (follow Orbic stock restore procedure)
```

---

## Safety & legal

- **Receive-only:** Krestle never transmits. The firmware locks block CC1101 TX, BLE advertising, and serial command handling. Do not disable these locks.
- **Local laws:** Only monitor radio activity you are legally allowed to observe in your jurisdiction.
- **Your own device:** Rooting and modding your own Orbic RC400L is your responsibility. This guide is provided as-is.

---

## Next steps after install

- Tune detection thresholds in `daemon/kresteld/src/detection.rs`
- Add custom baselines via the dashboard (`Mark as expected`)
- Export incident slices for post-field analysis
- Contribute improvements back to the repo
