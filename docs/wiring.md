# Project Krestel — Bench Wiring Guide

Beginner-friendly wiring notes for the receive-only sensor backpack on the **Orbic Speed RC400L**.
Nothing here has been built or measured on a real unit yet. Anything marked **BENCH-VERIFY** must be
checked on your own hardware before you solder or close the case.

> **Architecture hold — do not permanently solder the USB hub yet.** The RC400L USB-C port is documented as a charging/data connection and is used as a USB peripheral for host-side management. USB host/OTG mode on the exact RC400L board and firmware is not established. A USB hub requires the Orbic to act as the host and source VBUS. The internal hub + `/dev/ttyACM0` ESP32 design is only valid if that host role, power path, and device enumeration are proven on the actual PCB revision. If it cannot host, the design needs a different validated ESP32 link (for example, UART or an authenticated network transport).

Diagram: [`../hardware/wiring-diagram.svg`](../hardware/wiring-diagram.svg)

![Project Krestel bench wiring diagram](../hardware/wiring-diagram.svg)

> **Receive-only reminder:** every add-on here only listens. The ESP32-S3 runs `krestel-rf`, which
> keeps the CC1101 in receive and uses passive BLE scanning only. Wiring does not change that, but
> keep the build exactly as described so nothing gets repurposed by accident.

---

## 1. Parts

| Part | Role |
| :--- | :--- |
| Orbic Speed RC400L (rooted) | Host computer + cellular observer |
| SL2.1A **or** FE1.1s micro USB 2.0 hub (bare board) | Splits the single internal USB bus into sensor ports |
| Bare-PCB Wi-Fi adapter: `MT7601U` / `RT5370` (2.4 GHz) **or** `MT7612U` / `MT7610U` (2.4 + 5 GHz) | Hub Port 1, passive monitor mode (`mon0`) |
| ESP32-S3 SuperMini | Hub Port 2, runs `krestel-rf` (Sub-GHz + passive BLE) |
| TI CC1101 module (3.3 V) | Sub-GHz receiver wired to the ESP32-S3 over SPI |
| 3000 mAh Li-Ion (the Orbic pack) | Power source |
| Power-MUX / backfeed protection | Keeps USB-C charging power and sensor power from fighting |
| Regulated 5 V boost converter, **≥ 1 A** continuous | Clean 5 V rail for the sensors |
| 30 AWG Kynar wire-wrap wire | Signal and power leads |
| Copper tape | RF shield between sensors and the Qualcomm modem |

---

## 2. Orbic internal USB pads → USB hub

The RC400L has one external USB-C port. The proposed hub taps the internal USB data pads **behind** that port. This is a conceptual topology only; it requires proof that the SoC/controller can operate as a USB host and provide a compliant VBUS source. The current documentation does not establish either fact.

| Orbic internal pad | Hub upstream pin | Wire | Notes |
| :--- | :--- | :--- | :--- |
| **D+** | USB D+ (DP) | Green | **BENCH-VERIFY** exact pad location on your PCB revision |
| **D−** | USB D− (DM) | White | **BENCH-VERIFY** exact pad location on your PCB revision |
| **GND** | GND | Slate / black | **BENCH-VERIFY**; common ground for the whole backpack |
| VBUS | **do not connect** | — | Sensor 5 V comes from the boost rail, not from the Orbic's USB VBUS |

Tips:
* Find D+/D− by tracing the USB-C receptacle pins with the power off and battery unplugged, then confirm continuity with a multimeter. Pad positions differ between PCB revisions, so do not copy a photo from another unit blindly.
* Keep D+ and D− the same length, short, and twisted together.
* Do not force USB host mode or attach a hub until host capability has been demonstrated on the exact unit. Whether this unit can be USB host while charging remains **UNVERIFIED**.

---

## 3. Hub ports → sensors

### Hub Port 1 → bare-PCB Wi-Fi monitor adapter

| Hub Port 1 | Wi-Fi adapter |
| :--- | :--- |
| D+ | D+ |
| D− | D− |
| 5V | 5V (VBUS) |
| GND | GND |

> **Verify the `3.18.x` kernel driver BEFORE soldering.** Plug the adapter into the RC400L through a
> normal USB hub first and confirm it enumerates (`lsusb`, `dmesg`) and supports monitor mode on the
> Orbic's own kernel. A driver working on a modern Linux PC does **not** guarantee it works on `3.18.x`.

The Wi-Fi antenna goes along the **bottom-right rim**, away from the CC1101.

### Hub Port 2 → ESP32-S3 SuperMini (USB)

| Hub Port 2 | ESP32-S3 SuperMini |
| :--- | :--- |
| D+ | USB D+ |
| D− | USB D− |
| 5V | 5V pin |
| GND | GND |

If the Orbic successfully enumerates the ESP32-S3 as a USB CDC device, it should expose a tty node (the exact name must be discovered; do not hard-code `/dev/ttyACM0` without checking). Firmware is built with `ARDUINO_USB_MODE=1` and `ARDUINO_USB_CDC_ON_BOOT=1`. Telemetry is **one way in software**: the sensor only sends NDJSON lines out, and the firmware throws away any bytes the host sends in. This section is conditional on the USB-host architecture gate above.

---

## 4. ESP32-S3 SuperMini ↔ TI CC1101 (SPI)

These pins come straight from `firmware/krestel-rf/src/hal/cc1101_driver.h`
(`kDefaultCc1101Pins = {12, 13, 11, 10, 9, 8}`, order SCK, MISO, MOSI, CSN, GDO0, GDO2) and match the
pinout table in `firmware/krestel-rf/README.md`.

| CC1101 pin | ESP32-S3 SuperMini | Wire color in diagram | Notes |
| :--- | :--- | :--- | :--- |
| **VCC** | **3V3** | Orange | **CC1101 is 3.3 V ONLY — never connect to 5 V!** |
| **GND** | GND | Slate | |
| **SCK** | **GPIO12** | Blue | SPI clock — **BENCH-VERIFY** |
| **MISO / SO** | **GPIO13** | Cyan | CC1101 → ESP32 — **BENCH-VERIFY** |
| **MOSI / SI** | **GPIO11** | Blue | ESP32 → CC1101 — **BENCH-VERIFY** |
| **CSN** | **GPIO10** | Light blue | Chip select — **BENCH-VERIFY** |
| **GDO0** | **GPIO9** | Purple | Async serial OOK data / pulse-edge timing — **BENCH-VERIFY** |
| **GDO2** | **GPIO8** | Purple dashed | Optional, **unused** by the current firmware (set to high-impedance) — **BENCH-VERIFY** |

**BENCH-VERIFY** (from the firmware comment): check the defaults against your board's silkscreen.
GPIO33–37 may be used by octal PSRAM on some ESP32-S3 modules, but not on the typical SuperMini with
4 MB quad flash. None of the pins above are in that range.

CC1101 modules label pins differently and in different orders. **Match by pin name, not position.**

Other firmware constants marked **BENCH-VERIFY**: 26.000 MHz crystal frequency words, 74 dB RSSI
offset, band calibration registers, OOK modem settings, calibration delay, and 4 MB flash size.

---

## 5. Power path

```text
3000 mAh Li-Ion ──► Power-MUX / backfeed protection ──► regulated 5 V boost ──► 5 V rail
                                                                              ├─► USB hub 5 V input
                                                                              │     └─► Hub Port 1 ─► Wi-Fi adapter
                                                                              └─► ESP32-S3 5V pin
                                                                                    └─► onboard 3.3 V regulator ─► CC1101 VCC (3.3 V ONLY)
```

* Sensors get a **regulated 5 V** rail, never raw battery voltage (3.0–4.2 V).
* The ESP32-S3's onboard regulator makes the 3.3 V for the CC1101. Do not feed the CC1101 from 5 V.
* All grounds join together: battery GND, hub GND, ESP32-S3 GND, CC1101 GND, Orbic USB GND pad.
* Battery polarity and the pack connector pinout are **BENCH-VERIFY**.
* **Peak current:** placeholder estimate ≈ **399 mA** on the 5 V rail with every sensor at peak,
  ≈ **519 mA** with a 30% margin. Pick a boost converter rated **≥ 1 A continuous at 5 V**.
  See [`power-budget.md`](power-budget.md). Replace with multimeter readings.

---

## 6. Antenna separation & RF / thermal layout

Looking into the open backplate:

| Corner / zone | What goes there | Why |
| :--- | :--- | :--- |
| **Upper-left** | CC1101 + 433/915 MHz helical (or flex) antenna, SMA boss | Farthest from the Wi-Fi antenna |
| **Top edge** | ESP32-S3 ceramic BLE antenna | Clear of the battery and copper shielding |
| **Middle** | USB hub | Short USB leads to both ports |
| **Lower-left** | Boost converter + thermal vents | Heat escapes through rear vents |
| **Bottom-right** | Wi-Fi monitor antenna | Away from the CC1101 |
| Modem side | Copper tape shield between sensor radios and the Qualcomm modem | Cuts interference between radios |

Keep the battery cell, boost converter, Qualcomm modem, and external radio modules physically
separated. Copper tape must not touch exposed pads or pins — insulate with Kapton tape first.

---

## 7. Mandatory pre-solder / pre-charge safety checklist

Do these **before soldering** the permanent build:

- [ ] Back up anything important on the Orbic; confirm you can still boot it normally.
- [ ] Identify D+, D− and GND pads on **your** PCB revision with a multimeter (power off, battery unplugged). **BENCH-VERIFY**
- [ ] Confirm the RC400L can act as USB host (OTG), enumerate a CDC device, and source VBUS on the exact PCB/firmware revision. **ARCHITECTURE GATE — MUST PASS BEFORE SOLDERING**
- [ ] Confirm the Wi-Fi adapter enumerates and supports monitor mode on kernel `3.18.x`. **BENCH-VERIFY**
- [ ] Check the ESP32-S3 SuperMini pin labels against `cc1101_driver.h` (GPIO12/13/11/10/9/8). **BENCH-VERIFY**
- [ ] Check CC1101 module pin names and that it is a 3.3 V module.

Do these **before closing the enclosure**:

- [ ] With the boost converter disconnected from the sensors, measure its output: it must be **5.0 V ± 5%**, not higher.
- [ ] Confirm CC1101 VCC reads **3.3 V**, never 5 V.
- [ ] Check for shorts between 5 V and GND, and between 3.3 V and GND, before connecting the battery.
- [ ] Confirm battery polarity.
- [ ] **Verify simultaneous charging + USB host (OTG) role:** plug in USB-C charging and confirm the battery charges **and** the hub, Wi-Fi adapter and ESP32-S3 stay enumerated. **BENCH-VERIFY**
- [ ] Confirm the Power-MUX / backfeed protection stops charging VBUS and the sensor rail from back-feeding each other.
- [ ] Run for 30+ minutes and check boost converter, battery and modem temperatures by touch / sensor.
- [ ] Confirm the hub enumerates all sensors under load.
- [ ] Only then glue/screw the backplate closed.

If anything fails, stop and fix it on the bench — do not seal the case around an unverified power path.
