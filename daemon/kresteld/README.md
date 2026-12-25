# kresteld — Project Krestel host daemon

`kresteld` is the passive middleman that runs on the Orbic RC400L. It reads versioned NDJSON sensor events, keeps every observation, groups related ones into incidents, stores the index in SQLite (WAL), rotates raw capture files separately, decides pocket buzz/LED patterns, and serves a read-only local API for the dashboard.

This is a skeleton you can run on any Linux box today by replaying a file or piping stdin. It does **not** yet open `/dev/diag`, `mon0`, or `/dev/ttyACM0`, and it does not draw the 1.4" LCD. Those inputs can feed the same NDJSON path later.

## Language and dependencies

* Rust 2021, **zero external crates**.
* JSON is parsed and written by `src/json.rs`.
* SQLite is the system `libsqlite3` through a small FFI layer in `src/sqlite.rs`. `build.rs` links `libsqlite3.so.0` by exact name, so the `libsqlite3-dev` symlink is not required. Override with `KRESTELD_SQLITE_LIB` / `KRESTELD_SQLITE_LIB_DIR` for a cross sysroot.
* The release profile is size-oriented (`opt-level = "z"`, LTO) for the 512 MB ARMv7 host.

## Four stages

1. **Acquisition** (`src/acquisition.rs`) — reads stdin or a replay file, enforces a line-size limit without buffering a huge line, and validates the v1.0 envelope: `schema_version` (1.x), `sensor_id`, `session_id`, `monotonic_ms` (unsigned integer), `wall_time` (ISO-8601 or null), `event_kind`, `radio_context.radio`, `measurements`, `classification` (`event_type`, `urgency`, `observed_vs_inferred`, `reasons`), and `confidence`. Bad lines are quarantined and counted as `parse_errors`. The daemon keeps going.
2. **Detection** (`src/detection.rs`) — per-radio hooks for `cell-diag0`, `wifi-mon0`, `esp32-cc1101`, and `esp32-ble0`. A single unusual indicator is surfaced immediately. Low-confidence observations are never dropped. `subghz_repeated_pattern` stays a repeated pattern. `ble_unknown_device` stays an observation, not a tracking accusation. 433.92 MHz observations are capped at Yellow. `krestel-rf` heartbeats are checked for receive-only lock fields.
3. **Classification** (`src/classification.rs`) — Urgency and Confidence stay independent. Headlines follow confidence only:
   * Low / Medium: cautious, e.g. "Odd cell tower ID request", "Repeated 433.92 MHz pattern", "Unfamiliar Bluetooth device".
   * High: "Likely Stingray detected", "Likely fake Wi-Fi copycat", "Likely Wi-Fi disconnect flood".
   * Confirmed: "Stingray detected", "Wi-Fi disconnect flood confirmed".
4. **Incidents and storage** (`src/incidents.rs`, `src/storage.rs`) — alertable observations in the same session within `--window-ms` (default 15000, using `monotonic_ms`) are grouped. Raw observations are always kept as their own rows. Grouping does not change Urgency or Confidence. The incident headline follows the most urgent member.

## Storage layout

```text
<data-dir>/
  index/krestel.sqlite      # WAL index: sessions, observations, incidents, members,
                            # baseline_history, quarantine, alerts, sensors, meta
  index/krestel.sqlite-wal
  captures/raw-NNNNNN.ndjson
  quarantine/               # reserved directory; rejected lines are also stored in the quarantine table and raw captures
```

* `PRAGMA journal_mode=WAL` and `PRAGMA foreign_keys=ON`.
* Writes are batched in transactions (default 64).
* Raw capture rotation deletes the oldest `*.ndjson` / `*.qmdl` / `*.pcap` files **inside the captures directory only**. It never deletes the SQLite database, WAL, or SHM files. A unit test snapshots the index before and after rotation and requires it to be identical.
* Reserved metadata headroom (default 256 MiB) is reported with the index size. If free space falls below the unused reserved headroom, `headroom_ok` is false. Rotation still never touches the index.
* Marking an observation expected appends a `baseline_history` row with the original urgency, confidence, event type, and headline. The observation row is not updated.

## Pocket alerts

See [../../docs/pocket-alerts.md](../../docs/pocket-alerts.md). The engine is `src/alerts.rs`. Output is a structured action (haptic steps, LED, LCD) recorded by a stub driver. Optional phone payloads are local-only and off by default.

## Read-only HTTP API

`kresteld serve --data-dir DIR --bind 127.0.0.1:8080`

| Method | Path | Result |
| :--- | :--- | :--- |
| GET | `/api/v1/session` | Session, raw events (NDJSON envelope), grouped incidents, baseline history |
| GET | `/api/v1/health` | Parse errors, row counts, sensor lock state, storage sizes |
| GET | `/api/v1/alerts` | Alert actions, including suppressed ones |
| GET | `/api/v1/export/<id>` | `inc-<n>`, `<n>`, or `obs-<n>` as a JSON attachment |
| other methods | any | 405, `Allow: GET, HEAD` |

Every response includes:

```text
Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none';
X-Content-Type-Options: nosniff
```

Exports also send `Content-Disposition: attachment`. JSON output escapes `<`, `>`, and `&`. There are no write endpoints.

## Receive-only rules

* No packet injection, no transmit path, no shell commands, no outbound network clients.
* The HTTP server only answers GET/HEAD.
* Sensor input is read-only.

## Build and test

```sh
cd daemon/kresteld
cargo build --release
cargo test

./target/debug/kresteld replay --input fixtures/replay-travel.ndjson --data-dir /tmp/krestel-data --verbose
cat fixtures/replay-travel.ndjson | ./target/debug/kresteld stdin --data-dir /tmp/krestel-data
./target/debug/kresteld mark-expected --data-dir /tmp/krestel-data --observation 2 --note "known lab tower" --at 2026-12-24T16:00:00Z
./target/debug/kresteld rotate --data-dir /tmp/krestel-data --limit-bytes 2500
./target/debug/kresteld serve --data-dir /tmp/krestel-data --bind 127.0.0.1:8080
```

Useful replay options: `--window-ms`, `--profile quiet_travel|balanced|aggressive_field`, `--stealth`, `--quiet-hours START-END` (minutes from midnight), `--local-minute`, `--cooldown-ms`, `--phone-notifications`, `--capture-limit-bytes`, `--capture-segment-bytes`, `--reserved-bytes`, `--max-line-bytes`.

## Not done yet

* Live readers for `/dev/diag` QMDL and monitor-mode PCAP. The ESP32 serial/FIFO/PTY NDJSON reader exists (`kresteld live`) and has been tested with simulated input only.
* Host clock offset estimation from heartbeat arrival times (offsets can be supplied in code; replay currently uses each sensor's `monotonic_ms` as-is).
* Framebuffer drawing and real GPIO / vibration hardware. Alert actions are produced and logged.
* Cross-compiling for ARMv7 on the RC400L.


## Live input and live dashboard

```sh
kresteld live --input /dev/ttyACM0 --data-dir /data/krestel --bind 127.0.0.1:8787 --web-dir /usr/share/krestel/web
```

* `--input` (or `--input-serial`) is opened **read-only** (`O_RDONLY`, non-blocking). `kresteld` never writes to the sensor.
* If the device is missing, `kresteld` records `input_waiting` and retries. On disconnect it records a `gap` (`input_disconnected`), drops any partial line, and reopens; on reconnect it records `input_reconnected`.
* Partial lines are held until the newline arrives.
* Incidents are published while the stream runs, so the API shows them live.
* `--web-dir` serves the dashboard. Without it, `./web`, `../web`, or `../../web` is used if present. `--no-web` serves the API only.
* Extra read-only endpoints: `/api/v1/incidents`, `/api/v1/observations?since=<id>`, `/api/v1/coverage`, `/api/v1/locks`, and Server-Sent Events at `/api/v1/events/stream?since=<id>`.
* Set serial line options separately if needed: `stty -F /dev/ttyACM0 115200 raw -echo`.
