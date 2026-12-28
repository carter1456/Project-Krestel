# Project Krestel — Hardware Validation Gates

Status: **NOT HARDWARE-VALIDATED**. This document defines the evidence required before calling a Krestel build deployable. A source review, host unit test, or successful cross-compile is not a hardware test.

Do not solder the permanent assembly, close the enclosure, enable irreversible ESP32 eFuses, or describe a radio path as operational until its relevant gate below has passed and the results are recorded.

## 1. Known RC400L interfaces and unresolved topology

Research has established several concrete facts that should guide the design:

- The RC400L is based on the Qualcomm MDM9207 and is an ARMv7 Linux hotspot. Its user guide lists 512 MB RAM, 256 MB flash, and a USB-C charging/data port. Confirm the installed firmware and ABI on the actual unit before building a daemon binary.
- EFF Rayhunter documents the RC400L as a supported device and describes Qualcomm diagnostic access through `/dev/diag`. This makes native cellular DIAG acquisition a real integration path to investigate, not a hypothetical interface.
- Kismet's measured USB layout for an RC400L connected to an external Linux host identifies USB interface 2 as DIAG and interface 3 as AT for USB ID `05c6:f622`. That mapping describes the modem when it is attached to an external host; it must not be confused with device-local paths on the Orbic.
- The DIAG interface is exclusive: only one client can own it at a time. Common Qualcomm DIAG clients open `/dev/diag` with `O_RDWR` and use ioctls plus log-mask writes to configure capture. This is diagnostic-state control, not an RF transmit operation, but it is not a read-only file handle. Krestel needs an explicit opt-in, narrow command allowlist, and safe refusal when Rayhunter or another process already owns DIAG. Do not kill or replace an existing consumer. See [cellular acquisition design](cellular-acquisition.md).
- EFF's RC400L documentation identifies the Wi-Fi radio as Qualcomm QCA6174 and describes Wi-Fi client mode. This does not prove monitor-mode access from the stock kernel/firmware; a dedicated external adapter still needs driver and monitor-mode validation.
- The RC400L USB-C port is documented for charging/data and is used as a USB peripheral for host-side management/ADB. USB host/OTG operation on the exact RC400L PCB and firmware has not been established. Therefore, the proposed internal USB hub and ESP32 `/dev/ttyACM0` path are **architecture-blocked pending proof of host role, VBUS sourcing, and enumeration**. Do not solder the hub into the permanent assembly until that gate passes.

The next software integration targets should be: (1) determine whether `/dev/diag` is available and safely shareable (normally exclusive), (2) add a dedicated Qualcomm DIAG acquisition/parser path with fixture-based tests, (3) identify a proven ESP32 transport to the Orbic (USB host only if confirmed, otherwise a separately validated UART or authenticated network bridge), and (4) verify QCA6174/external Wi-Fi monitor support independently.

## 2. Record the exact test article

For every test run, record:

- Orbic Speed RC400L hardware / PCB revision, firmware build, kernel version, and available userspace / init implementation.
- ESP32-S3 board/module marking, flash size, USB interface mode, and firmware commit SHA.
- CC1101 module manufacturer, board revision, crystal marking/frequency, and antenna used.
- Wi-Fi adapter exact chipset, USB ID, kernel driver, and regulatory domain, if fitted.
- Battery part number, capacity marking, protection circuit, boost converter, USB hub, and power-mux parts.
- Krestel daemon commit SHA, compiler target triple, libc ABI, SQLite library version, and binary hash.
- Test date, instruments (including calibration status), operator, raw logs, and pass/fail result.

A result applies only to the recorded hardware and software combination. Do not generalize it to other board revisions or adapter variants.

## 2. Build and artifact integrity

| Gate | Pass criteria | Evidence to retain |
| --- | --- | --- |
| Portable firmware core | Host tests compile with warnings treated as errors and all tests pass. | CI run URL and full test log. |
| ESP32-S3 target | Both PlatformIO environments esp32s3-supermini and esp32s3-locked compile with the resolved framework and library versions. | CI run URL, PlatformIO package versions, ELF and firmware hashes. |
| Receive-only audit | Source audit and linked locked-firmware audit both pass. | Audit logs and exact ELF hash. |
| Daemon host build | Rust tests pass; release binary builds for the actual Orbic CPU architecture and userspace ABI. | rustc -Vv, target triple, linker details, binary hash. |
| Runtime compatibility | Binary starts on the actual Orbic firmware, finds the expected SQLite shared library, creates the data layout, and survives reboot. | uname -a, file / readelf output, startup logs, reboot test. |
| Installer | Syntax and static checks pass; install, upgrade, stop, start, status, and uninstall/recovery procedures are exercised on a disposable test installation. | Command transcript and resulting filesystem/service state. |

CI now produces a statically linked ARMv7 musl daemon candidate and runs a replay/SQLite smoke test under QEMU using a Cortex-A7 CPU model. This validates basic 32-bit ARM execution and SQLite integration, but QEMU is not the RC400L kernel, userspace, USB stack, or physical device.

A target compile is necessary but does not prove that a binary can execute on the Orbic. Existing RC400L community tooling identifies an ARMv7 hard-float musl target (`armv7-unknown-linux-musleabihf`) for at least one firmware family, but this must be confirmed against the exact unit with `uname -m`, `file`, `readelf`, and the dynamic linker before selecting a target. The daemon currently links SQLite through FFI, so confirm whether the Orbic has a compatible `libsqlite3` or build/link SQLite statically. Do not assume glibc or Bionic.

## 3. ESP32-S3 and CC1101 bench gates

Perform these tests on a current-limited bench supply before connecting the sensor to the Orbic battery or closing the enclosure.

### Electrical and boot

- Verify every connection against the exact board/module silkscreen and schematic; do not infer pin positions from another revision.
- Confirm CC1101 VCC remains within its specified 3.3 V supply range during boot, retune, BLE activity, and USB output.
- Check for shorts, reversed polarity, unexpected back-powering, and excessive regulator heating.
- Confirm USB enumeration, stable reset behavior, and that the firmware reports its exact build identity and receive-only lock manifest.
- Confirm the sensor recovers from USB disconnect/reconnect without requiring a manual reset.

### CC1101 identity and receive path

- Read and record PARTNUM and VERSION over SPI. Treat all-zero, all-one, or unstable reads as a failed hardware probe.
- Read back critical configuration registers after initialization and after each retune; compare against the intended configuration.
- Use a known, lawful, low-power test source in a shielded or otherwise controlled setup. Do not transmit over the air outside an authorized test arrangement.
- Verify actual center frequency, receiver bandwidth, modulation assumptions, RSSI response, sensitivity, and false-trigger rate independently for every configured band.
- Repeat measurements across multiple signal levels and with the antenna disconnected / terminated as appropriate to establish the noise baseline.
- Verify retune gaps are reported and that coverage never claims simultaneous reception across frequencies.
- Force a missing-device condition and confirm Sub-GHz acquisition stays disabled and reports subghz_sensor_unavailable; it must not create observations from a floating SPI bus.

The frequency words, crystal assumption, RSSI offset, calibration registers, OOK settings, and GPIO mapping remain bench-verification items until these tests pass.

### BLE passive scan

- Confirm the scanner starts and remains in passive mode after repeated resets.
- Use an independent BLE protocol capture in a controlled lab to verify the sensor does not send scan requests, connect, advertise, or initiate GATT traffic.
- Compare received advertisement counts against a known test advertiser and record missed packets, duplicate behavior, queue drops, and CPU / heap use.
- Exercise queue saturation and confirm drop counters increase without memory corruption or a watchdog reset.

A compile-time setting is not sufficient evidence that the radio emitted no active scan traffic; verify over the air.

## 4. Orbic host and acquisition gates

- Confirm USB host / OTG operation on the exact RC400L firmware while charging and while operating from battery.
- Enumerate each attached USB device and record vendor/product IDs, driver binding, and kernel logs.
- Verify the ESP32 serial device path is stable across cold boot, warm reboot, unplug/replug, and hub re-enumeration. Do not assume /dev/ttyACM0 is permanent.
- Verify the daemon opens the sensor read-only and never sends commands or writes bytes to the serial device.
- Exercise missing device, disconnect, reconnect, partial NDJSON line, malformed JSON, invalid UTF-8, oversize line, burst traffic, and sustained traffic.
- Confirm every rejected input is quarantined with bounded memory use, and that a reconnect does not silently concatenate partial records.
- Confirm sensor boot IDs / monotonic clock resets are represented as new clock segments; do not correlate unrelated clock epochs.
- Record actual USB throughput, event loss, line latency, and sensor queue overflow during a sustained run.

### Cellular DIAG and Wi-Fi are distinct acquisition projects

The RC400L has a documented Qualcomm DIAG path (`/dev/diag`) and a QCA6174 Wi-Fi radio, but Krestel does not yet implement or validate those acquisition paths. The current installer / serial path must not be represented as native cellular or Wi-Fi acquisition. Before either radio is called operational, it needs:

1. A verified supported interface on the actual Orbic firmware and kernel.
2. A documented, read-only acquisition method and permissions.
3. A parser tested against captured fixtures and malformed input.
4. Explicit channel / band coverage and gap accounting.
5. A hardware test with known signals and independently checked observations.
6. A statement of what the interface cannot observe.

Do not infer that the DIAG stream is already parsed by Krestel merely because `/dev/diag` exists. Do not infer monitor-mode support from a Wi-Fi chipset name.

## 5. Daemon, API, storage, and long-run gates

- Run cargo test and all firmware host tests on every release candidate.
- Test the daemon with the actual serial device, not only replay files and FIFOs.
- Verify the HTTP API binds to loopback by default. Do not expose it to a LAN or hotspot clients until authentication and a documented remote-access threat model exist.
- Test malformed request lines, oversized headers, slow clients, repeated connections, SSE reconnects, and clients that disconnect without reading.
- Run at least 24-hour soak tests with realistic event rates; record RSS, heap, CPU, thread count, file descriptors, event throughput, and dropped events.
- Test a database restart after forced power loss. Confirm WAL recovery, schema compatibility, and no loss of already committed observations.
- Fill the capture quota and verify rotation deletes only eligible capture files, never the SQLite database, WAL, or shared-memory files.
- Test export and dashboard endpoints with large datasets. Responses must be bounded and paginated; no endpoint should require loading the entire observation history into RAM.
- Verify that logs and exports do not leak credentials, private identifiers, or unnecessary raw payloads.

## 6. Power, thermal, and enclosure gates

- Measure battery-side and 5 V rail current for Orbic-only, BLE-only, CC1101-only, Wi-Fi (if implemented), typical active, and all-radio peak conditions.
- Measure boost efficiency under load, rail ripple, transient droop, and startup current.
- Verify charging and sensor operation simultaneously without USB VBUS backfeed or battery protection trips.
- Measure battery, modem, ESP32, CC1101, hub, and boost-converter temperatures during a multi-hour run at realistic ambient temperature.
- Measure actual runtime to the device's safe low-battery cutoff; do not publish estimates as measured runtime.
- Re-check RF performance with the final enclosure, shielding, antennas, battery, and all radios operating. Shielding and antenna placement can detune or desensitize the receiver.

## 7. Release decision

A release may be called **bench-validated** only when the relevant electrical, radio, host, and soak gates have passed with retained evidence.

A release may be called **RC400L hardware-validated** only when the exact Orbic model / firmware / PCB revision has passed the host, acquisition, power, and recovery gates.

A release may be called **field-ready** only after a controlled field trial confirms coverage reporting, reconnect behavior, alert quality, storage behavior, battery runtime, and safe operation over the intended duration.

Until then, use the precise labels:

- **Implemented** — code exists.
- **Host-tested** — host-side tests pass.
- **Target-compiled** — the target firmware or daemon binary compiles.
- **Bench-validated** — the relevant physical subsystem passed documented bench tests.
- **RC400L-validated** — the exact Orbic configuration passed its documented tests.
- **Field-validated** — the complete assembly passed a documented field trial.

Never promote a feature to a higher status based only on a lower status.


## 8. External references used for the current hardware assumptions

These references inform the design but do not replace testing the exact hardware revision:

- Orbic RC400L user guide / specifications (MDM9207, 512 MB RAM, 256 MB flash, USB-C charging/data): https://manualzz.com/doc/55313555/verizon-orbic-speed-mobile-hotspot-user-guide
- EFF Rayhunter RC400L device notes (QCA6174 Wi-Fi radio and supported RC400L platform): https://efforg.github.io/rayhunter/orbic.html
- EFF Rayhunter supported-device notes (Qualcomm `/dev/diag` interface): https://github.com/EFForg/rayhunter/blob/main/doc/supported-devices.md
- Kismet Qualcomm DIAG source documentation (DIAG stream, data types, exclusive client behavior): https://kismetwireless.net/docs/readme/datasources/cell-diag/
- Kismet USB modem interface map (RC400L USB ID `05c6:f622`, interface 2 DIAG, interface 3 AT when connected to an external host): https://kismetwireless.net/docs/readme/datasources/cell-usb/
- Espressif ESP32-S3 datasheet (ESP32-S3FH4R2 has 4 MB in-package flash and 2 MB QSPI PSRAM): https://documentation.espressif.com/esp32_s3_datasheet_en.pdf
- PlatformIO partition-table override documentation: https://docs.platformio.org/page/platforms/espressif32.html
- Texas Instruments CC1101 datasheet (PARTNUM reset value 0x00, VERSION reset value 0x14, status register definitions): https://www.ti.com/lit/ds/symlink/cc1101.pdf

The Kismet USB interface numbers describe the RC400L when it is enumerated by an external USB host. They are not names for device-local Linux nodes and must not be copied into the Orbic daemon configuration without inspecting the actual unit.
