# Cellular acquisition on the Orbic RC400L

Status: **RESEARCHED INTERFACE; KRESTEL ACQUISITION NOT IMPLEMENTED OR HARDWARE-VALIDATED.**

The RC400L is a Qualcomm MDM9207 platform. EFF Rayhunter supports the RC400L and uses the Qualcomm DIAG driver exposed as `/dev/diag`. Kismet also documents the RC400L's external USB modem interface layout. This gives Krestel a real cellular acquisition path to investigate, but it is not equivalent to a ready-made passive read stream.

## The DIAG ownership and control problem

Qualcomm DIAG clients commonly:

1. Open `/dev/diag` with read/write access.
2. Issue driver ioctls to select or switch logging mode.
3. Register diagnostic clients and configure buffering.
4. Send log/event mask configuration packets.
5. Read the resulting diagnostic stream.

Therefore, a Krestel DIAG implementation must **not** be described as a read-only file handle. It needs a narrow, auditable control surface. These diagnostic setup writes configure what the modem reports; they are not intended to transmit RF, but they still modify modem diagnostic state.

The DIAG device is normally exclusive to one owner. Rayhunter, Qualcomm diagnostic services, or another capture tool may already hold it. Krestel must never kill another owner or silently take over.

## Required design

### 1. Explicit ownership

- Keep DIAG disabled by default until an operator explicitly enables cellular acquisition.
- Before opening the device, inspect `/proc/*/fd` for existing owners and check device permissions.
- If another process owns DIAG, emit a `cell_diag_busy` / degraded-sensor status and stop. Do not kill or signal the owner.
- Acquire a process lock for Krestel's own DIAG worker so two Krestel instances cannot compete.
- Release the file descriptor and process lock cleanly on shutdown and errors.
- Record which process owned DIAG, when ownership began/ended, and whether capture gaps occurred. Never log raw subscriber identifiers in ordinary service logs.

### 2. Narrow command allowlist

The DIAG bridge may only perform the minimum documented operations needed to enable and receive the selected diagnostic log classes.

- Allow only the required logging-mode, DCI registration, buffering, and log/event-mask configuration operations.
- Deny NV/EFS writes, modem configuration changes, band changes, SIM operations, AT commands, arbitrary DIAG packet injection, and undocumented commands.
- Keep the allowlist in one auditable module and add tests that reject every non-allowlisted operation.
- Preserve the strict no-transmit firmware guard for the ESP32/CC1101 path. DIAG setup must not weaken or bypass that guard.
- Document the exact ioctl numbers, argument layouts, log masks, and supported firmware versions before enabling the feature on hardware.

If the original logging configuration cannot be read and safely restored, Krestel must document that limitation and require explicit operator acknowledgement before changing it.

### 3. Capture and parsing pipeline

- Treat the DIAG transport as a byte stream, not a TTY and not newline-delimited JSON.
- Implement and test framing, escaping, CRC validation, partial-frame handling, and bounded frame sizes.
- Preserve original raw QMDL/DIAG captures in the capture ring before decoding.
- Parse only explicitly supported Qualcomm log packet types. Unknown packet types go to a bounded quarantine/capture path; never guess their meaning.
- Convert validated decoded records into Krestel's normalized event schema with source packet type, decoder version, observed fields, timestamp provenance, and confidence.
- Emit explicit gap events for read errors, buffer overruns, modem resets, clock resets, and decoder loss.
- Keep cellular observation and inference separate. A generic identity request or encryption change is not proof of an IMSI catcher.

### 4. Licensing and implementation options

- `linux-msm/diag` is BSD-3-Clause licensed and provides DIAG message routing. It may be useful as a transport/reference component, but it does not itself provide all the cellular interpretation Krestel needs.
- EFF Rayhunter is a valuable RC400L compatibility and behavior reference. Do not copy GPL-licensed implementation code into this MIT-licensed repository without a deliberate licensing decision. A separately licensed helper process is possible, but its IPC boundary and distribution terms must be explicit.
- A clean-room parser based on documented Qualcomm DIAG framing and public 3GPP message specifications is another option. It still requires captured fixtures and hardware validation.

## Acceptance tests

Before calling cellular monitoring implemented:

- A missing `/dev/diag` is reported cleanly and does not crash the daemon.
- An existing DIAG owner causes a safe refusal; no process is killed or preempted.
- Only allowlisted setup operations can be emitted; fuzzed or malformed command requests are rejected.
- Captured frames pass framing/CRC tests; truncated, oversized, malformed, and unknown frames are bounded and quarantined.
- A known test capture decodes deterministically to expected normalized events.
- Modem reset, clock discontinuity, buffer overflow, and reader disconnect are represented as gaps.
- A multi-hour capture does not grow memory without bound or silently lose data.
- The test article's exact RC400L hardware/firmware revision and DIAG owner are recorded.

## References

- EFF Rayhunter RC400L device documentation: https://efforg.github.io/rayhunter/orbic.html
- EFF Rayhunter supported devices and Qualcomm DIAG notes: https://github.com/EFForg/rayhunter/blob/main/doc/supported-devices.md
- Kismet Qualcomm DIAG source and single-owner constraints: https://kismetwireless.net/docs/readme/datasources/cell-diag/
- Qualcomm DIAG LSM example showing `/dev/diag` opened with `O_RDWR`: https://github.com/bcyj/android_tools_leeco_msm8996/blob/master/diag/src/diag_lsm.c
- BSD-3-Clause Qualcomm DIAG router: https://github.com/linux-msm/diag
- 3GPP LTE and NR RRC specifications: https://www.3gpp.org/ftp/Specs/archive/36_series/ and https://www.3gpp.org/ftp/Specs/archive/38_series/

The RC400L's USB interface numbers documented by Kismet refer to the modem when attached to an external Linux USB host. They are not device-local `/dev/ttyUSB*` names.
