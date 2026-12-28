# Project Krestel: Multi-Spectrum Pocket WIDS & RF Anomaly Sensor

> **Open-source hardware & software specification (v2)** — proposed low-latency, receive-only RF situational-awareness and post-field investigation instrument.
>
> **Implementation status (2026-12-28): NOT HARDWARE-VALIDATED.** The BOM, internal USB hub, USB-host role, Wi-Fi monitor adapter, power stack, and native cellular DIAG path are design targets, not a proven assembly. The current daemon consumes NDJSON from replay/serial/PTY/FIFO inputs; it does not yet acquire native `/dev/diag` or Wi-Fi monitor-mode data. ESP32 firmware compiles in CI. CI also builds a statically linked ARMv7 musl daemon candidate and exercises replay/SQLite under QEMU; no physical RF or Orbic integration test has passed.

## Overview & Design Philosophy
**Project Krestel** is a proposed all-in-one, pocket-sized multi-spectrum Wireless Intrusion Detection System (WIDS) and RF anomaly sensor built around a rooted **Verizon Orbic Speed (RC400L)** hotspot. It is still in hardware bring-up and software integration; the design below must not be read as proof that the complete device currently works.

Project Krestel is intentionally an **aggressive, low-latency RF situational-awareness instrument** rather than a conservative enterprise IDS. Its primary purpose is to identify, surface, and preserve unusual wireless activity quickly during field use. False positives are acceptable when they preserve potentially useful observations, provided alerts are clearly distinguished from confirmed security incidents.

> **Alert early. Record everything observable. Preserve context. Investigate afterward.**

The detection engine prioritizes:
* Fast notification of unusual radio activity.
* High sensitivity to unexpected protocol behavior.
* Immediate visibility into potentially interesting events.
* Continuous preservation of supporting telemetry.
* Correlation of observations across multiple radio systems.
* Post-field investigation through the local web dashboard.

### Dual-Axis Alert Model: Urgency vs. Confidence
Every detection carries **two independent attributes** so the instrument never hides an interesting observation just because proof is incomplete:

| Axis | Level | Meaning |
| :--- | :--- | :--- |
| **Urgency** | **Green** | Normal monitoring. |
| | **Yellow** | Unusual activity detected. |
| | **Orange** | Significant anomaly requiring attention. |
| | **Red** | Immediate investigation recommended. *(Does not automatically mean a confirmed attack.)* |
| **Confidence** | **Low** | Unusual observation without sufficient supporting evidence yet. |
| | **Medium** | Multiple suspicious characteristics or deviations from baseline. |
| | **High** | Strong technical evidence supporting the classification. |
| | **Confirmed** | Independently verified through authorized research or testing. |


### Blunt High-Confidence Headlines
When Confidence reaches **High** or **Confirmed**, the field screen and dashboard drop cautious technical phrasing and say what it looks like straight—while still keeping the underlying Urgency/Confidence tags and raw evidence right underneath:

| Confidence | How the device speaks | Example headline |
| :--- | :--- | :--- |
| **Low / Medium** | Honest early warning, no accusation | *"Odd cell tower ID request"*, *"Repeated 433 MHz pattern"*, *"Unknown Bluetooth device"* |
| **High** | Direct, blunt callout ("likely") | **"Likely Stingray detected"**, **"Likely fake Wi-Fi copycat"**, **"Likely Wi-Fi deauth attack"** |
| **Confirmed** | Straight statement | **"Stingray detected"**, **"Evil twin attack confirmed"**, **"Deauth flood confirmed"** |

---

## 1. System Architecture & Hardware Bill of Materials (BOM)
The RC400L is a **Qualcomm MDM9207** ARMv7 embedded Linux hotspot with limited memory/storage and a single external USB-C data/charging port. The internal USB bus splitter and co-processor backpack below are a **proposed topology only**. USB-host/OTG operation, VBUS sourcing, and internal USB test-pad locations have not been established on the exact RC400L board/firmware. Do not solder the hub or close the enclosure until those gates pass.

| Subsystem | Hardware Component | Interface & Role |
| :--- | :--- | :--- |
| **Core Host & Cellular** | **Orbic Speed RC400L** (Rooted + inactive SIM) | Intended host for `kresteld`, SQLite WAL metadata, capture storage, and dashboard. `/dev/diag` is a documented Qualcomm acquisition interface, but Krestel does not yet open or parse it; DIAG ownership is exclusive and setup commonly requires controlled `O_RDWR`/ioctl/log-mask operations. Framebuffer access also remains unverified. |
| **Internal Bus Expander** | **SL2.1A or FE1.1s Micro USB 2.0 Hub** | Proposed only. Requires proof that the exact RC400L PCB/firmware supports USB host mode, correct role switching, safe VBUS sourcing, and charging isolation. No internal pad location is validated. |
| **Dedicated Wi-Fi Sniffer** | **Bare-PCB MediaTek `MT7601U` or `RT5370` (2.4 GHz only)** — *or* dual-band **`MT7612U` / `MT7610U` (2.4 + 5 GHz)** | Proposed external adapter. No selected adapter/driver combination has been validated on the RC400L kernel, and Krestel does not yet ingest `mon0`. Monitor mode and channel coverage must be proven before purchase or soldering. |
| **Sub-GHz & BLE Co-Processor** | **ESP32-S3 SuperMini + TI CC1101 Module** | Proposed sensor. Firmware compiles for ESP32-S3 in CI and is designed for receive-only CC1101 + passive BLE scanning. Physical CC1101 calibration, over-the-air passive-scan verification, USB CDC enumeration, and the Orbic host link remain unvalidated. `/dev/ttyACM*` is conditional on proven USB-host support. |
| **Power & Thermal Stack** | **3000mAh Li-Ion + Power-MUX / Backfeed Protection + Regulated 5V Boost Rail + optional `aboot` autoboot mod** | Proposed only. No battery, boost converter, VBUS isolation, peak-current, thermal, or runtime measurements exist. Do not connect a battery or charging path until the electrical design is reviewed and bench-tested. |

### Mandatory Hardware Validation (Before Permanent Fabrication)
Validate all of the following directly on the **actual Orbic RC400L** unit before designing/closing the final enclosure:
* USB controller host/OTG capabilities and power-role switching behavior.
* Internal USB test-pad identification and signal integrity (`D+`, `D-`, `GND`).
* Actual kernel version, build flags, and `CONFIG_*` options (`3.18.x` embedded tree).
* External USB hub enumeration under load (all sensors attached).
* External Wi-Fi chipset driver compatibility and reliable monitor-mode support (**do not assume modern Linux driver support guarantees `3.18.x` compatibility**).
* `/dev/diag` availability and actual diagnostic message coverage on the specific RC400L firmware.
* Framebuffer (`/dev/fb0`) availability, pixel format, and LCD access permissions.
* Usable flash storage and sustained write behavior.
* Simultaneous battery charging and USB host operation (with backfeed/power-MUX protection).

### Power & Thermal Management
* **Regulated 5V Sensor Rail:** Feed the SL2.1A/FE1.1s hub, Wi-Fi adapter, ESP32-S3, and CC1101 through a regulated 5V boost converter with proper power-path isolation and peak-current headroom.
* **Measured Power Budget:** Measure actual startup and scanning peak draw per subsystem, then compute realistic runtime from:
  * Usable battery capacity
  * Boost-converter efficiency
  * Hotspot base consumption
  * Wi-Fi adapter peak consumption
  * ESP32-S3 consumption
  * CC1101 consumption
* **Thermal Separation & Monitoring:** Monitor SoC and battery temperatures where supported; maintain physical separation between the battery cell, boost converter, Qualcomm modem, and external radio modules.
* **Optional `aboot` Autoboot Mod:** Back up `mtdblock7` off-device first and verify exact offsets for your specific RC400L firmware build before writing—bad offsets can brick the unit.

---

## 2. Physical Hardware Integration & Wiring
Proposed enclosure concept only: add-on modules may eventually sit inside a **12 mm deeper 3D-printed rear housing** with internal brass standoffs, thermal spacing, and RF shielding. Do not fabricate the final enclosure until the exact board, antenna, thermal, and power layout is validated.

1. **USB Bus Tap & Power Routing — HOLD:**
   * Do not solder to presumed internal `D+`/`D-` pads until the exact board revision and schematic/test-pad locations are identified.
   * Do not force USB Host (OTG) mode until host capability, role switching, VBUS source behavior, and charging coexistence are demonstrated on the exact unit.
   * If the RC400L cannot act as a host, redesign the ESP32 transport rather than attempting to force an unsupported USB topology.
2. **Radio Isolation & Antennas — PROPOSED PLACEMENT ONLY:**
   * **Sub-GHz (CC1101):** Proposed upper-left placement with a compact **433/915 MHz helical coil antenna** (or dual-band flex PCB antenna) wired to SMA/U.FL; matching and sensitivity are unmeasured.
   * **BLE (ESP32-S3):** Proposed ceramic/PCB antenna along the top edge, clear of the battery cell and copper shielding; range and desense are unmeasured.
   * **Monitor Wi-Fi (`mon0`):** Proposed bare PCB dongle on Hub Port 1; no adapter, antenna placement, monitor-mode driver, or coexistence behavior has been validated.

---

## 3. Software Architecture & Standardized Event Protocol
Two-layer split designed for low RAM/CPU overhead, clean open-source boundaries, and independent testing:

* **Layer 1 — `krestel-rf` (ESP32-S3, C++ / Arduino-ESP32):** Firmware is target-compiled in CI and designed for receive-only CC1101 acquisition plus passive BLE scanning, with a bounded serial ring buffer and versioned NDJSON heartbeats. Actual CC1101 RF calibration, BLE over-the-air passivity, USB CDC enumeration, queue-loss behavior, and physical sensor operation are **not bench-validated**. The firmware's receive-only gate is source-audited and its locked ELF is audited in CI.
* **Layer 2 — `kresteld` (Orbic Linux, Rust):** The implemented path currently consumes replay files, stdin, FIFO/PTY, or read-only serial NDJSON. The following native sources are planned, not implemented:
  1. **Acquisition targets:** Qualcomm `/dev/diag` (exclusive DIAG ownership and controlled logging setup required), Wi-Fi monitor-mode capture (`mon0`, adapter/driver not selected), and ESP32 `/dev/ttyACM*` NDJSON (only if the Orbic USB-host architecture is proven).

  The remaining logical stages are:
  2. **Detection:** Identifies measurable anomalies and protocol deviations without hiding single-indicator observations.
  3. **Classification:** Assigns independent **Urgency** (`Green`/`Yellow`/`Orange`/`Red`) and **Confidence** (`Low`/`Medium`/`High`/`Confirmed`) scores and preserves the contributing measurements.
  4. **Incident Management:** Preserves raw observations and groups same-radio observations within the configured time window. Cross-radio events are kept separate unless a validated shared identifier or explicit evidence-based rule links them; time proximity alone is not causal evidence. Ring-buffered captures and dashboard delivery are implemented in the daemon, while `/dev/fb0` output remains unverified.

### Versioned NDJSON Sensor Event Format
Every sensor event uses versioned newline-delimited JSON containing:
* `schema_version` — e.g., `"1.0"`
* `sensor_id` — e.g., `"cell-diag0"`, `"wifi-mon0"`, `"esp32-ble0"`, `"esp32-cc1101"`
* `session_id` — active field-walk identifier
* `monotonic_ms` — monotonic timestamp (**source of truth for same-sensor temporal ordering; cross-radio correlation requires independently validated clock alignment and shared evidence**)
* `wall_time` — ISO-8601 UTC wall-clock timestamp when available (**human-readable records**)
* `radio_context` — frequency, band, Wi-Fi channel/dwell context, or cellular RAT
* `measurements` — measured signal characteristics (RSSI, noise floor, SNR, burst duration, rate, etc.)
* `classification` — event type + urgency + raw/observed-vs-inferred indicator
* `confidence` — `low` | `medium` | `high` | `confirmed`

### Storage & Retention Architecture
* **Metadata (`SQLite` in `WAL` mode):** Batched writes for observations, grouped incidents, baselines, false-positive annotations, and sensor coverage stats.
* **Raw Captures (separate files):** `QMDL`, `PCAP`, and raw `NDJSON` stored independently with **size-limited capture ring buffers** and configurable retention.
* **Reserved Metadata Headroom:** Dedicated reserved storage quota for the SQLite incident index—**raw capture rotation must never delete or corrupt the incident database.**
* **Incident Slice Tagging:** Orange/Red incidents tag `[start_ts - 15s, end_ts + 30s]` windows for compact slice exports.

---

## 4. Detection Pipelines (Aggressive Observational Mode)

### A. Cellular Observation Pipeline (Qualcomm `/dev/diag`)
Building on EFF Rayhunter's diagnostic parsing architecture:
* Validate `/dev/diag` availability and actual diagnostic message coverage on the specific RC400L firmware.
* Keep **LTE** as the primary target; retain **2G/3G** detection where supported while accounting for regional network availability.
* **Do not require multiple indicators before raising an initial warning**—surface individual unusual observations immediately (`Yellow`/`Orange`/`Red`, starting at `Low`/`Medium` confidence) and raise confidence when indicators correlate.
* Distinguish **observed protocol behavior** from **inferred malicious intent**.
* Record as separate observable events:
  * Null-cipher selections (`EEA0` / `A5/0`)
  * Unusual identity requests (unsolicited permanent IMSI vs. TMSI)
  * Unexpected redirections / RAT downgrades
  * Abrupt connection drops / RRC releases
  * Serving-cell transitions, TAC changes, neighbor-cell lists, and available signal metrics
* Maintain local cellular baselines **without** treating every unfamiliar cell tower as inherently malicious.

### B. Wi-Fi Passive Monitoring (`mon0` separate from `wlan0`)
Dedicated passive capture hardware separate from the management AP:
* **Configurable channel-priority profiles** and **adjustable channel dwell times**.
* **Explicit channel coverage reporting and capture-gap accounting**—**never imply simultaneous multi-channel coverage on a single-channel radio.**
* Passive observation of beacons, probes, deauthentication (`0x0C`), and disassociation (`0x0A`) frames.
* Duplicate SSID/BSSID comparisons, encryption capability diffs, and vendor IE comparisons against configurable baselines.
* Immediate field visibility for suspicious networks; **any active association or captive-portal inspection (`wlan0_sta`) remains strictly separately authorized and manually initiated.**

### C. Sub-GHz Adaptive Detection (ESP32-S3 + CC1101, Receive-Only)
Explicitly enforces **receive-only** operation. Uses frequency-specific observation schedules across **315 / 433.92 / 868 / 915 MHz** and documents clearly that a four-frequency sweep is **sequential observation, not simultaneous reception**.

Adaptive detection considers:
* Estimated local noise floor & relative signal-strength elevation (not just fixed RSSI thresholds).
* Burst duration, repetition frequency, and frequency occupancy.
* Modulation characteristics and signal timing patterns.
* Repeated identical OOK/ASK transmissions are classified as **repeated patterns**, *not* automatically labeled replay attacks.
* **433.92 MHz activity** stays visible and generates **low-to-moderate alerts** where appropriate without automatically treating ordinary consumer traffic (weather stations, TPMS, doorbells) as malicious.

### D. BLE Passive Observation (ESP32-S3 GAP Scanning)
* Advertisement-rate monitoring, device-address rotation tracking, and repeated advertisement pattern detection.
* Manufacturer-data observation and persistent sighting history.
* Time-window and location-context correlation where available.
* **Distinguishes unknown devices from suspicious devices**—a tracker advertisement or unfamiliar Bluetooth module generates an *observation*, not an automatic accusation of malicious tracking.
* Retains historical sightings so repeated observations can be investigated later in the portal.

---

## 5. Post-Field Web Dashboard (`http://192.168.1.1:8080`)
Hosted over the Orbic's local **WPA2/WPA3 management AP** for post-field investigation—helping researchers inspect what happened, separate environmental noise from interesting behavior, and export clean evidence.

### Core Views
1. **Observation Timeline (Raw + Grouped):**
   * Preserves **both raw observations and correlated incidents**.
   * Navigate smoothly between individual observations, grouped incidents, original capture files, and historical baselines.
   * Filter by **Urgency**, **Confidence**, radio, sensor, and session/date.
2. **Independent Urgency & Confidence Breakdown:**
   * Displays **Urgency** and **Confidence** separately on every card and detail view.
   * Shows *why* an observation fired and every measured metric that contributed to its score.
3. **Sensor Coverage View:**
   * Active radios and monitored frequencies.
   * Wi-Fi **channel coverage**, exact dwell durations, and **capture gaps** (no implied simultaneous coverage).
   * Sensor uptime, last successful heartbeat, and missing/degraded sensor warnings.
4. **Incident Detail & False-Positive Feedback:**
   * Mark an observation as **expected**.
   * Add known infrastructure (cell, AP, RF baseline, BLE device) to a baseline — **baseline changes are logged with history**, never silently overwriting past classifications.
   * Annotate incidents with field notes.
   * Preserve observations for later research.
   * Export selected evidence (cropped `PCAP`/`QMDL` slices or full session captures).
5. **Pocket Health Bar:**
   * Battery %, SoC/battery temperature, free flash / ring-buffer & reserved metadata usage, and live sensor heartbeats.

### Dashboard Security
* **Read-only by default** — loading pages or opening alerts never initiates active probing or AP association.
* **Untrusted metadata handling:** Escape all rendered wireless metadata (SSIDs, BLE names, vendor IEs, HTTP headers, portal titles) and ship a **restrictive Content Security Policy (`CSP`)**.
* Serve capture downloads with `Content-Disposition: attachment` and `X-Content-Type-Options: nosniff`.
* WPA2/WPA3 management AP + optional PIN/session token on `:8080`.

---

## 6. On-Device Firmware UX & 1.4-Inch LCD (`/dev/fb0`)
Glanceable pocket UI showing state instantly from arm's length:
* **Color-coded Urgency headers:** **Green** (`CLEAR`), **Yellow** (`WATCH`), **Orange** (`ALERT`), **Red** (`HIGH`), paired with a compact Confidence pill (`LOW`/`MED`/`HIGH`/`CONF`) when active.
* **4 Cycleable Screens (short button press):**
  1. **Status Home:** Urgency banner, 4 radio heartbeat pills (`CELL` `WIFI` `SUB` `BLE`), battery %, `REC` dot, incident count.
  2. **Latest Observation:** Trigger summary, Urgency + Confidence tags, peak RSSI, time ago, `:8080` hint.
  3. **Live Activity & Coverage:** Per-radio sparkline bars, active Wi-Fi channel/Sub-GHz band indicator, free flash %.
  4. **Control / AP Status:** AP state (`AP OFF`/`AP ON`), `192.168.1.1:8080`, ESP32 link health, SoC/battery temp.
* **Physical Controls:**
  * **Short press:** Wake screen / cycle views.
  * **Double press:** Drop a **Field Bookmark** into the observation timeline.
  * **2–3s hold:** Toggle management Wi-Fi AP & dashboard ON/OFF.
  * **5s+ hold:** Acknowledge current alert banner (keeps full record logged).
  * **Optional Stealth Mode:** Screen auto-off with brief status LED / coin-motor pulse for Orange/Red alerts.

---

## 7. Incremental Development Roadmap
1. **Validate the Orbic platform** (kernel `3.18.x`, USB OTG/test pads, `/dev/diag`, `/dev/fb0`, flash, power) and establish cellular diagnostic acquisition.
2. **Implement the cellular observation pipeline** and SQLite WAL incident/observation database.
3. **Establish passive Wi-Fi capture** (`mon0`) with channel-priority profiles and explicit coverage/gap accounting.
4. **Implement `krestel-rf` firmware** on ESP32-S3 for passive BLE and receive-only CC1101 acquisition.
5. **Integrate the standardized versioned NDJSON event protocol** (monotonic + wall-clock timestamps).
6. **Build evidence-backed detection and correlation** (independent Urgency + Confidence scoring; cross-radio grouping only when shared evidence and clock alignment justify it).
7. **Implement the 1.4" LCD interface and local post-field dashboard** (Coverage, Timeline, Feedback, Exports).
8. **Run battery, thermal, storage-rotation, and extended field testing.**

## 8. Proposed Open-Source Repository Layout (GitHub)
```text
project-krestel/
├── docs/
│   ├── PROJECT_KRESTEL.md          # This spec (v2)
│   ├── event-schema.md             # Versioned NDJSON sensor event schema
│   ├── wiring.md                   # Pinouts, power-MUX, 5V rail, antenna layout
│   └── kernel-drivers.md           # RC400L 3.18.x driver & hardware validation log
├── hardware/
│   └── enclosure/                  # Extended 12mm backplate STL/STEP/3MF files
├── firmware/
│   └── krestel-rf/                 # ESP32-S3 + CC1101 receive-only firmware
├── daemon/
│   └── kresteld/                   # Rust 4-stage daemon + SQLite WAL + /dev/fb0 + HTTP
└── web/                            # Escaped, read-only-by-default static dashboard
```

## Receive-Only Security Lockdowns
Project Krestel is built to stay a **listener** and to resist being flipped into an attacker tool, without losing any passive detection feature. Details: [`docs/security-lockdowns.md`](docs/security-lockdowns.md).

* **Non-overridable RX-only build lock** (`firmware/krestel-rf/include/krestel/rx_lock.h`): building with the lock disabled, or with Sub-GHz transmit, BLE advertising, or a serial command interface enabled, fails at compile time.
* **Deeper CC1101 guard:** besides blocking transmit commands, TX FIFO and PATABLE writes, the guard checks register *values* (MCSM1 state transitions, PKTCTRL0 random-TX mode, FREND0, test registers) and refuses settings burst writes. Every refused operation increments `lock_violation_count` and raises a red `rx_lock_violation` event.
* **One-way USB + passive BLE:** no serial command parser (inbound bytes are discarded and counted), and BLE scanning is hard-coded passive.
* **Verifiable lock status:** a boot `rx_lock_manifest` event and heartbeat fields (`rx_lock`, `serial_rx_disabled`, `ble_active_scan`, `subghz_tx_compiled`) let `kresteld` and the dashboard check that the sensor runs a locked build.
* **CI symbol audit:** `scripts/audit-rx-only.sh` checks sources and compiled objects/firmware for forbidden transmit, advertising, command, or injection code.
* **Optional production profile:** `pio run -e esp32s3-locked`. Hardware locks (ESP32-S3 Secure Boot v2, Flash Encryption, disabling download/JTAG) are irreversible and must only be enabled manually on a finalized unit.

---

## Legal & Safety Note
Intended strictly for **defensive passive monitoring**, personal privacy awareness, and authorized research on your own networks and hardware. Check local laws regarding RF, Wi-Fi, and cellular reception before capturing traffic in public spaces.
