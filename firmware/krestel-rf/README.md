# krestel-rf — ESP32-S3 + CC1101 receive-only firmware

`krestel-rf` is the Layer-1 co-processor firmware for **Project Krestel** (see
`../../PROJECT_KRESTEL.md`). It runs on an **ESP32-S3 SuperMini** paired with a **TI CC1101**
module and emits **NDJSON schema 1.0** events and heartbeats over USB-CDC serial
(`/dev/ttyACM0` on the Orbic host). The event format is specified in
`../../docs/event-schema.md`.

## Strictly receive-only

* The CC1101 is used **only in receive**. Every SPI header byte goes through
  `include/krestel/cc1101_rx_guard.h`, a whitelist that **rejects** `STX` (0x35),
  `SFSTXON` (0x31), `SFTX` (0x3B), `SWOR` (0x38), TX FIFO writes (0x3F single, 0x7F burst)
  and PATABLE writes. Rejected operations are counted (`cc1101_rejected_spi_ops` in heartbeats)
  and never reach the bus. The policy is also checked at compile time with `static_assert`.
* BLE uses **passive scanning only** (`setActiveScan(false)`): no SCAN_REQ is sent and the
  firmware never connects to advertisers.
* No transmission, deauthentication, jamming, or active probing exists anywhere in this firmware.

## Sequential sweep limitation

The CC1101 is a single-channel radio. The 315.0 / 433.92 / 868.0 / 915.0 MHz sweep is
**sequential observation, not simultaneous reception**. Default dwell times are
250 / 500 / 250 / 250 ms (433.92 MHz prioritized). Each completed dwell emits a `coverage`
record, each retune emits a `gap` record (`gap_reason: frequency_switch`), and a sweep cycle
that takes longer than planned emits `subghz_cycle_overrun_gap`. Coverage records carry
`sequential_sweep: true` and `simultaneous_reception: false`.

## Detection behavior

* **Sub-GHz**: per-frequency rolling local noise floor (lower-half median of a 32-sample window,
  resistant to short bursts). A burst starts at floor + 10 dB and ends below floor + 6 dB.
  Each burst is surfaced immediately (single-indicator early warning) with `reasons[]` listing
  noise floor, peak, delta dB, burst duration and repeat count. Repeated identical OOK/ASK bursts
  (matching timing fingerprint from GDO0 edge capture) are classified as
  `subghz_repeated_pattern`, never as a replay. 433.92 MHz urgency is capped at `yellow`.
* **BLE**: bounded 48-entry table with least-recently-seen eviction. Emits `ble_unknown_device`
  (low confidence, observation only), `ble_persistent_sighting`, `ble_addr_rotation_pattern`
  (new address with the same manufacturer/payload fingerprint) and `ble_ad_rate_spike`.
  Unknown devices are never accused of tracking.
* **Output**: 24-line static ring buffer; if USB-CDC stalls and the buffer fills, new lines are
  dropped and counted in `dropped_count`, reported in every heartbeat.

## Pinout — ESP32-S3 SuperMini ↔ CC1101 (defaults, bench-verify)

| CC1101 pin | ESP32-S3 SuperMini | Notes |
| :--- | :--- | :--- |
| VCC | 3V3 | CC1101 is 3.3 V only — never 5 V |
| GND | GND | |
| SCK | GPIO12 | SPI clock |
| MISO / SO | GPIO13 | |
| MOSI / SI | GPIO11 | |
| CSN | GPIO10 | chip select |
| GDO0 | GPIO9 | async serial OOK data / edge timing |
| GDO2 | GPIO8 | optional, unused |

Pins are defined in `src/hal/cc1101_driver.h` (`kDefaultCc1101Pins`).

## Build and flash

Requires PlatformIO (`pip install platformio`).

```bash
cd firmware/krestel-rf
pio run                       # build ESP32-S3 firmware
pio run -t upload             # flash over USB-C
pio device monitor -b 115200  # watch NDJSON output
```

## Host unit tests (no ESP toolchain needed)

```bash
cd firmware/krestel-rf
g++ -std=c++17 -Wall -Wextra -Werror -O2 -Iinclude -Isrc \
    -DKRESTEL_TEST_CXX='"g++"' -DKRESTEL_TEST_INCLUDE='"include"' \
    test/test_core.cpp src/core/*.cpp -o /tmp/test_core && /tmp/test_core
```

## Serial NDJSON quick test

```bash
stty -F /dev/ttyACM0 115200 raw -echo
timeout 15 cat /dev/ttyACM0 | python3 -c 'import sys,json
for line in sys.stdin:
    line=line.strip()
    if not line: continue
    try:
        e=json.loads(line); print(e["sensor_id"], e["event_kind"], e["classification"]["event_type"], e["classification"]["urgency"], e["confidence"])
    except ValueError:
        print("non-JSON:", line)'
```

## Layout

```text
krestel-rf/
├── platformio.ini
├── include/krestel/      portable core headers (no Arduino/ESP-IDF dependencies)
│   ├── event_types.h     Urgency, Confidence, EventKind, SensorEvent (schema 1.0)
│   ├── ndjson_encoder.h  safe JSON escaping + NDJSON v1.0 serialization
│   ├── ring_buffer.h     fixed-size line ring buffer with dropped_count
│   ├── cc1101_rx_guard.h receive-only SPI whitelist
│   ├── subghz_detector.h adaptive Sub-GHz detection + sequential sweep
│   └── ble_tracker.h     passive BLE observation tracker
├── src/core/             portable core implementation
├── src/hal/              ESP32-S3 CC1101 SPI driver + NimBLE passive scanner
├── src/main.cpp          Arduino/FreeRTOS wiring (compiled only under ARDUINO)
└── test/test_core.cpp    host unit tests
```

## Verification status

* Portable core: compiled with `g++ -std=c++17 -Wall -Wextra -Werror -O2` and covered by host unit tests.
* ESP32-S3 hardware layer (`src/hal`, `src/main.cpp`): **not yet cross-compiled or run on hardware.**
  Constants marked `BENCH-VERIFY` (26 MHz crystal frequency words, RSSI offset 74 dB, band
  calibration registers, OOK modem settings, pin mapping, flash size) must be checked on the
  actual CC1101 module and SuperMini board.
