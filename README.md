# Project Krestel

Project Krestel is a pocket-sized, **receive-only** wireless sensor built around a rooted Orbic Speed RC400L hotspot. It listens to nearby cell, Wi-Fi, Sub-GHz, and Bluetooth activity, flags anything unusual, and lets you review it afterwards in a local web dashboard.

> **Status: early development.** Most of this repo is design work, simulations, and bench drafts. Nothing here has been tested on a real RC400L yet.

## Try it now

Open [`krestel-web-demo.html`](krestel-web-demo.html) in any browser. It's a single-file, clickable preview of the dashboard that runs straight from disk, with no server and no internet. All of its data is **fake example data**.

## What's in here

| Path | What it is |
| :--- | :--- |
| [`PROJECT_KRESTEL.md`](PROJECT_KRESTEL.md) | Full specification: goals, hardware, detection pipelines, roadmap |
| [`krestel-web-demo.html`](krestel-web-demo.html) | Standalone clickable dashboard demo (fake data) |
| [`web/`](web/) | Dashboard source (HTML/CSS/JS) the demo is built from |
| [`firmware/krestel-rf/`](firmware/krestel-rf/) | ESP32-S3 + CC1101 firmware for Sub-GHz receive and passive Bluetooth scanning |
| [`daemon/kresteld/`](daemon/kresteld/) | Rust background service for the hotspot: reads sensor events, stores incidents, plans pocket alerts |
| [`hardware/`](hardware/) | Wiring diagram, power budget calculator, draft 3D-printed backplate |
| [`docs/`](docs/) | Event format, security lockdowns, wiring, power budget, pocket alert patterns |
| [`scripts/`](scripts/) | Receive-only audit script and the web demo builder |

## Simulated or placeholder vs. hardware-tested

- **Dashboard and demo:** run on sample/replay data only. No live radio is connected.
- **`kresteld` daemon:** reads sample replay files, and its buzz/LED alerts are printed to a log instead of driving real hardware. It has not been built for the hotspot's ARM processor yet.
- **Firmware:** the portable core passes host unit tests. It has not been tested on a physical ESP32-S3 + CC1101 setup as part of this repo.
- **Hardware files:** wiring, power numbers, and backplate dimensions are **placeholders** until measured on a real RC400L with calipers and a meter.

## Receive-only locks

The firmware is locked to listening only:

- It refuses to build if the receive-only lock is turned off or transmit features are turned on.
- Every message to the CC1101 Sub-GHz chip goes through one guarded function that blocks transmit commands, transmit buffer/power writes, and settings that could switch the chip into transmit.
- Bluetooth scanning is hard-coded to passive mode, with no advertising or connections.
- The USB link only sends data out; bytes sent to the sensor are ignored and counted.
- Blocked attempts are reported as `rx_lock_violation` events, and [`scripts/audit-rx-only.sh`](scripts/audit-rx-only.sh) checks the source for transmit code.

Honest limit: these are software locks. Someone who physically replaces the firmware on a chip they control could remove them. See [`docs/security-lockdowns.md`](docs/security-lockdowns.md) for details.

## Legal note

Only monitor radio activity you are allowed to observe where you live, and follow local RF regulations.
