# Project Krestel

Project Krestel turns a rooted **Verizon Orbic Speed (RC400L)** mobile hotspot into a pocket-sized, **receive-only** wireless sensor by adding extra radio hardware inside a custom 3D-printed extended backplate. It listens to nearby cell, Wi-Fi, Sub-GHz, and Bluetooth activity, flags anything unusual, and lets you inspect it afterward in a local web dashboard.

> **Status: early development.** Most of this repo is design work, simulations, and bench drafts. Nothing here has been tested on a real RC400L yet.

## The hardware mod

Everything runs inside the modded Verizon Orbic Speed hotspot, with extra radios wired through a small internal USB hub behind the USB-C port:

- **Host & cellular (built-in):** Rooted **Verizon Orbic Speed RC400L** (Qualcomm MDM9207, ARMv7 Linux `3.18.x`) keeps cellular monitoring on its internal modem (`/dev/diag`), runs the `kresteld` service, drives the 1.4" screen, and hosts the local dashboard.
- **Internal USB hub:** Compact `SL2.1A` or `FE1.1s` USB 2.0 hub splits the single internal USB bus to feed the add-on radios.
- **Dedicated Wi-Fi monitor (add-on):** Bare-PCB MediaTek `MT7601U` / `RT5370` (2.4 GHz) or `MT7612U` / `MT7610U` (2.4 + 5 GHz) for passive monitor capture separate from the hotspot's own Wi-Fi chip. *(Verify kernel `3.18.x` driver support first.)*
- **Bluetooth + Sub-GHz co-processor (add-on):** **ESP32-S3 SuperMini** (passive BLE scanning) paired with a **TI CC1101** module (receive-only Sub-GHz) over USB serial (`/dev/ttyACM0`).
- **Power & case:** Regulated 5V boost rail with backfeed protection, 3000 mAh battery pack, and a draft extended backplate in [`hardware/enclosure/`](hardware/enclosure/).

![Project Krestel wiring diagram](hardware/wiring-diagram.svg)

## Try it now

Open [`krestel-web-demo.html`](krestel-web-demo.html) in any browser. It's a single-file, clickable preview of the dashboard that runs straight from disk, with no server and no internet. All of its data is **fake example data**.

To run the **live** loop with no hardware, using a simulated sensor that writes NDJSON into a FIFO that `kresteld` reads:

```sh
scripts/run-bench.sh --smoke-test     # builds the release daemon, runs checks, cleans up
scripts/run-bench.sh                  # keeps running; open http://127.0.0.1:8787/
```

The dashboard served by `kresteld` shows a **LIVE DAEMON** badge and refreshes from SQLite. The standalone `krestel-web-demo.html` still shows **DEMO DATA** and fake example data. From another terminal:

```sh
scripts/krestel-ctl.sh health
scripts/krestel-ctl.sh incidents
scripts/krestel-ctl.sh coverage
scripts/krestel-ctl.sh tail
scripts/krestel-ctl.sh locks
scripts/krestel-ctl.sh export inc-1 out.json
```

The bench loop uses **simulated** sensor data. It has not run on a real RC400L or real radios. For the hotspot, see [`scripts/orbic/README.md`](scripts/orbic/README.md).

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
| [`scripts/`](scripts/) | Receive-only audit, web demo builder, bench simulator, `krestel-ctl.sh`, and the [`orbic/`](scripts/orbic/) RC400L bring-up kit |

## Simulated or placeholder vs. hardware-tested

- **Dashboard and demo:** run on sample/replay data only. No live radio is connected.
- **`kresteld` daemon:** reads sample replay files and live NDJSON from a read-only serial device, PTY, or FIFO (tested with simulated input only), and its buzz/LED alerts are printed to a log instead of driving real hardware. It has not been built for the hotspot's ARM processor yet.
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
