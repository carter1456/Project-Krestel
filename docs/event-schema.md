# Project Krestel — Sensor Event Schema (NDJSON v1.0)

Status: **v1.0, first milestone**. Implemented by the `krestel-rf` portable core
(`firmware/krestel-rf/include/krestel/event_types.h`, `ndjson_encoder`) and intended as the
ingest contract for `kresteld` (Acquisition stage) and the dashboard.

Every sensor emits **newline-delimited JSON (NDJSON)**: one complete JSON object per line,
UTF-8 encoded, terminated by a single `\n`. Lines never contain raw line breaks; any
newline inside a string value is escaped as `\n`.

> **Alert early. Record everything observable. Preserve context. Investigate afterward.**

---

## 1. Envelope

Every event, from every sensor, carries the same envelope. All fields are **required**.

| Field | Type | Description |
| :--- | :--- | :--- |
| `schema_version` | string | Always `"1.0"` for this schema. Consumers must reject or quarantine unknown major versions. |
| `sensor_id` | string | `cell-diag0`, `wifi-mon0`, `esp32-cc1101`, `esp32-ble0`, or `krestel-rf` (co-processor heartbeat/status covering both ESP32 radios). |
| `session_id` | string | Active field-walk identifier. `kresteld` assigns the session; `krestel-rf` uses its boot id (e.g. `rf-1a2b3c4d`) until the host maps it to the session. |
| `monotonic_ms` | unsigned integer | Monotonic timestamp in milliseconds. **Source of truth for cross-radio correlation.** |
| `wall_time` | string or `null` | ISO-8601 UTC (e.g. `2026-12-24T15:28:03.412Z`) when a wall clock is available, otherwise `null`. **Human-readable records only.** |
| `event_kind` | string | `observation` \| `heartbeat` \| `coverage` \| `gap` \| `status` |
| `radio_context` | object | Radio and frequency context (see §3). |
| `measurements` | object | Measured signal characteristics; keys depend on `event_type` (see §4). Values are numbers, strings, booleans, or `null`. |
| `classification` | object | `event_type`, `urgency`, `observed_vs_inferred`, `reasons[]` (see §5). |
| `confidence` | string | `low` \| `medium` \| `high` \| `confirmed` |

Unknown additional fields inside `radio_context` or `measurements` must be preserved by
consumers (forward compatibility within v1.x).

### `event_kind`

| Value | Meaning |
| :--- | :--- |
| `observation` | Something was heard/seen on a radio (including single-indicator early warnings). |
| `heartbeat` | Periodic sensor liveness + health counters. |
| `coverage` | A completed observation window on one channel/frequency, with its duration. |
| `gap` | A period during which a radio was **not** observing (channel/frequency switch, overrun, stall). |
| `status` | Sensor state change (sweep start, sensor degraded, link up/down). |

---

## 2. Timestamps

* **`monotonic_ms`** is the source of truth for ordering and **cross-radio correlation**.
  It never goes backwards within a sensor boot and is unaffected by clock changes.
  * `krestel-rf`: milliseconds since ESP32-S3 boot (`esp_timer_get_time() / 1000`).
  * `kresteld` sensors (`cell-diag0`, `wifi-mon0`): `CLOCK_MONOTONIC` on the Orbic host.
  * Because the ESP32-S3 and the Orbic have independent monotonic clocks, `kresteld`
    estimates an offset per `krestel-rf` boot from heartbeat arrival times and stores both
    the original `monotonic_ms` and the host-normalized value. Correlation windows use the
    normalized value; the raw value is preserved for audit.
  * A decrease in `monotonic_ms` from the same sensor indicates a reboot; `kresteld` starts
    a new clock segment.
* **`wall_time`** is for human-readable records and exports only. It is `null` whenever the
  clock is unknown — the ESP32-S3 has no reliable wall clock until `kresteld` provides time,
  so `krestel-rf` emits `null` and `kresteld` may fill in a derived wall time at ingest
  (recording that it was derived).

---

## 3. `radio_context`

| Key | Type | Used by |
| :--- | :--- | :--- |
| `radio` | string | Required. `cellular`, `wifi`, `subghz`, `ble`, `system`. |
| `frequency_mhz` | number | Sub-GHz (315.00, 433.92, 868.00, 915.00), Wi-Fi center frequency if known. |
| `channel` | integer | Wi-Fi channel. |
| `band` | string | e.g. `ISM433`, `2.4GHz`, `5GHz`. |
| `rat` | string | Cellular radio access technology: `LTE`, `UMTS`, `GSM`. |
| `dwell_ms` | integer | Planned dwell for the channel/frequency in coverage records. |

A single-channel radio (Wi-Fi monitor adapter, CC1101) observes **one channel/frequency at a
time**. Coverage and gap records describe sequential observation and must never be rendered as
simultaneous multi-channel/multi-frequency coverage.

---

## 4. `measurements` (by sensor)

Keys are snake_case. Units are part of the key name (`_dbm`, `_db`, `_ms`, `_pct`, `_per_s`).

* **Cellular (`cell-diag0`)**: `identity_requested` (`imsi`/`tmsi`/`imei`), `cipher`,
  `integrity`, `serving_cell_id`, `tac`, `pci`, `earfcn`, `rsrp_dbm`, `rsrq_db`,
  `neighbor_cells`, `direction`.
* **Wi-Fi (`wifi-mon0`)**: `ssid`, `bssid`, `rssi_dbm`, `security`, `vendor_oui`,
  `matching_bssids`, coverage: `planned_dwell_ms`, `observed_ms`, `frames`, `gap_ms`.
* **Sub-GHz (`esp32-cc1101`)**: `rssi_peak_dbm`, `noise_floor_dbm`, `elevation_db`,
  `burst_ms`, `repeats_in_window`, `repeat_window_ms`, `modulation` (`ook`/`ask`/`fsk`/`unknown`),
  `timing_fingerprint`, `dwell_bursts`; coverage: `planned_dwell_ms`, `observed_ms`, `samples`,
  `occupancy_pct`, `bursts`, `baseline_ready`, `sequential_sweep`, `simultaneous_reception`,
  `sweep_cycle`, `dwell_overrun_ms`; gaps: `gap_ms`, `gap_reason` (`frequency_switch`/`cycle_overrun`),
  `from_frequency_mhz`, `to_frequency_mhz`, `cycle_elapsed_ms`, `cycle_planned_ms`.
* **BLE (`esp32-ble0`)**: `address`, `address_type`, `rssi_dbm`, `connectable`, `company_id`,
  `manufacturer_data_hex` (hex-sanitized), `payload_fingerprint`, `name` (untrusted),
  `sightings`, `first_seen_monotonic_ms`, `seen_duration_ms`, `previous_address`,
  `shared_fp_addresses`, `ad_rate_per_s`, `baseline_ad_rate_per_s`.
* **Heartbeat (`krestel-rf`)**: `uptime_ms`, `heartbeat_seq`, `free_heap_bytes`,
  `dropped_count`, `dropped_bytes`, `ring_depth`, `cc1101_present`, `cc1101_status`,
  `cc1101_rejected_spi_ops`, `active_band`, `active_frequency_mhz`, `retune_pending`,
  `sweep_cycle`, `sequential_sweep`, `simultaneous_reception`, `noise_floor_dbm`,
  `subghz_bursts_total`, `ble_status`, `ble_passive_scan`, `ble_advertisements`, `ble_tracked`,
  `ble_queue_dropped`, `receive_only`.

---

## 5. `classification` and `confidence`

| Key | Type | Values |
| :--- | :--- | :--- |
| `event_type` | string | Stable snake_case identifier (see §6). |
| `urgency` | string | `green` (normal monitoring), `yellow` (unusual activity), `orange` (significant anomaly), `red` (immediate investigation recommended — **not** automatically a confirmed attack). |
| `observed_vs_inferred` | string | `observed` = directly measured protocol/signal behavior. `inferred` = interpretation derived from observations (typically assigned later by `kresteld` correlation). Sensor firmware emits `observed`. |
| `reasons` | array of strings | Human-readable explanation listing the exact metrics that contributed (noise floor, delta dB, burst ms, repeats, rates…). May be empty for plain heartbeats. |

`confidence` is independent of urgency:

| Value | Meaning |
| :--- | :--- |
| `low` | Unusual observation without sufficient supporting evidence. |
| `medium` | Multiple suspicious characteristics or deviations from baseline. |
| `high` | Strong technical evidence supporting the classification (also used for factual coverage/heartbeat records). |
| `confirmed` | Independently verified through authorized research or testing. Never assigned automatically by sensors. |

A single unusual indicator is enough to raise an initial warning (aggressive awareness);
correlation across indicators raises confidence rather than gating visibility.

---

## 6. Event types emitted by `krestel-rf` (v1.0 milestone)

| Sensor | `event_kind` | `event_type` | Default urgency / confidence |
| :--- | :--- | :--- | :--- |
| `esp32-cc1101` | observation | `subghz_burst` | yellow / low |
| `esp32-cc1101` | observation | `subghz_repeated_pattern` (repeated identical bursts; **not** labeled a replay) | yellow / medium (orange allowed off 433.92 MHz when strong) |
| `esp32-cc1101` | observation | `subghz_sustained_carrier` | yellow / low |
| `esp32-cc1101` | coverage | `subghz_coverage` | green / high |
| `esp32-cc1101` | gap | `subghz_retune_gap`, `subghz_cycle_overrun_gap` | green / high |
| `esp32-cc1101` | status | `subghz_sweep_start` | green / high |
| `esp32-ble0` | observation | `ble_unknown_device` | yellow / low |
| `esp32-ble0` | observation | `ble_persistent_sighting` | yellow / low |
| `esp32-ble0` | observation | `ble_addr_rotation_pattern` | yellow / low |
| `esp32-ble0` | observation | `ble_ad_rate_spike` | yellow / medium |
| `krestel-rf` | heartbeat | `heartbeat` | green / high |

433.92 MHz urgency is capped at `yellow` because it is a busy consumer band (weather stations,
TPMS, doorbells, key fobs). BLE unknown devices and persistent sightings are observations, not
accusations of tracking.

---

## 7. Examples

All lines below are valid JSON (validated with Python `json.loads`).

### 7.1 `cell-diag0` — single-indicator identity (IMSI) request

`wall_time` below is illustrative; on the RC400L it depends on the host clock being set.

~~~json
{"schema_version":"1.0","sensor_id":"cell-diag0","session_id":"walk-2026-12-24-a","monotonic_ms":184233,"wall_time":"2026-12-24T15:31:04.233Z","event_kind":"observation","radio_context":{"radio":"cellular","rat":"LTE","band":"B13"},"measurements":{"identity_requested":"imsi","request_message":"identity_request","prior_identity_in_use":"tmsi","serving_cell_id":41203715,"tac":41200,"pci":311,"earfcn":5230,"rsrp_dbm":-97.5,"direction":"downlink"},"classification":{"event_type":"cell_identity_request_imsi","urgency":"orange","observed_vs_inferred":"observed","reasons":["network requested permanent identity (IMSI) while a temporary identity (TMSI) was in use","single indicator; surfaced immediately without waiting for corroboration"]},"confidence":"low"}
~~~

### 7.2 `wifi-mon0` — channel coverage and duplicate-SSID observation

~~~json
{"schema_version":"1.0","sensor_id":"wifi-mon0","session_id":"walk-2026-12-24-a","monotonic_ms":240110,"wall_time":"2026-12-24T15:32:00.110Z","event_kind":"coverage","radio_context":{"radio":"wifi","channel":6,"frequency_mhz":2437.00,"band":"2.4GHz","dwell_ms":250},"measurements":{"planned_dwell_ms":250,"observed_ms":248,"frames":133,"beacons":41,"profile":"default-priority","sequential_hopping":true,"simultaneous_channels":false},"classification":{"event_type":"wifi_channel_coverage","urgency":"green","observed_vs_inferred":"observed","reasons":["single-channel radio observed channel 6 for 248 ms"]},"confidence":"high"}
{"schema_version":"1.0","sensor_id":"wifi-mon0","session_id":"walk-2026-12-24-a","monotonic_ms":240371,"wall_time":"2026-12-24T15:32:00.371Z","event_kind":"gap","radio_context":{"radio":"wifi","channel":11,"band":"2.4GHz"},"measurements":{"from_channel":6,"to_channel":11,"gap_ms":13,"gap_reason":"channel_switch"},"classification":{"event_type":"wifi_channel_gap","urgency":"green","observed_vs_inferred":"observed","reasons":["radio retuning from channel 6 to channel 11; no frames observed during gap"]},"confidence":"high"}
{"schema_version":"1.0","sensor_id":"wifi-mon0","session_id":"walk-2026-12-24-a","monotonic_ms":241002,"wall_time":"2026-12-24T15:32:01.002Z","event_kind":"observation","radio_context":{"radio":"wifi","channel":11,"frequency_mhz":2462.00,"band":"2.4GHz"},"measurements":{"ssid":"Cafe WiFi","bssid":"02:1a:2b:3c:4d:5e","rssi_dbm":-48,"security":"open","baseline_security":"wpa2-psk","matching_bssids":["a4:2b:b0:11:22:33","02:1a:2b:3c:4d:5e"],"vendor_oui_match":false},"classification":{"event_type":"wifi_duplicate_ssid","urgency":"orange","observed_vs_inferred":"observed","reasons":["SSID \"Cafe WiFi\" advertised by 2 different BSSIDs","security differs from baseline (open vs wpa2-psk)","vendor OUI differs from baseline AP"]},"confidence":"medium"}
~~~

### 7.3 `esp32-cc1101` — 433.92 MHz repeated pattern, sequential sweep coverage and gap

Generated by the host unit tests of the portable core:

~~~json
{"schema_version":"1.0","sensor_id":"esp32-cc1101","session_id":"walk-subghz","monotonic_ms":409,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"subghz","frequency_mhz":433.92,"band":"ISM433"},"measurements":{"rssi_peak_dbm":-61.0,"noise_floor_dbm":-101.0,"elevation_db":40.0,"burst_ms":6,"repeats_in_window":3,"repeat_window_ms":10000,"modulation":"ook","timing_fingerprint":2882343476,"dwell_bursts":3},"classification":{"event_type":"subghz_repeated_pattern","urgency":"yellow","observed_vs_inferred":"observed","reasons":["3 identical ook bursts (timing fingerprint abcd1234) within 10000 ms","repeated pattern only; repetition alone does not establish an attack","noise floor -101.0 dBm, peak -61.0 dBm, delta 40.0 dB, burst 6 ms, repeats 3","433.92 MHz is a busy consumer band (weather stations, TPMS, doorbells, fobs); urgency capped at yellow"]},"confidence":"medium"}
{"schema_version":"1.0","sensor_id":"esp32-cc1101","session_id":"walk-subghz","monotonic_ms":972,"wall_time":null,"event_kind":"coverage","radio_context":{"radio":"subghz","frequency_mhz":433.92,"band":"ISM433","dwell_ms":500},"measurements":{"planned_dwell_ms":500,"observed_ms":643,"samples":142,"occupancy_pct":29.6,"noise_floor_dbm":-101.0,"rssi_peak_dbm":-61.0,"bursts":6,"baseline_ready":true,"sequential_sweep":true,"simultaneous_reception":false,"sweep_cycle":0,"dwell_overrun_ms":143},"classification":{"event_type":"subghz_coverage","urgency":"green","observed_vs_inferred":"observed","reasons":["sequential sweep: coverage applies to this frequency only"]},"confidence":"high"}
{"schema_version":"1.0","sensor_id":"esp32-cc1101","session_id":"walk-subghz","monotonic_ms":329,"wall_time":null,"event_kind":"gap","radio_context":{"radio":"subghz","frequency_mhz":433.92,"band":"ISM433"},"measurements":{"from_frequency_mhz":315.00,"to_frequency_mhz":433.92,"gap_ms":3,"gap_reason":"frequency_switch"},"classification":{"event_type":"subghz_retune_gap","urgency":"green","observed_vs_inferred":"observed","reasons":["receiver retuning 315.00 -> 433.92 MHz; nothing observed during gap"]},"confidence":"high"}
~~~

### 7.4 `esp32-ble0` — unknown device, persistent sighting, address-rotation note

~~~json
{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"walk-ble","monotonic_ms":1000,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"ble","band":"2.4GHz"},"measurements":{"address":"4a:11:22:33:44:55","address_type":"resolvable_private","rssi_dbm":-70,"connectable":false,"company_id":76,"manufacturer_data_hex":"121900deadbeef","payload_fingerprint":2362101850,"sightings":1,"first_seen_monotonic_ms":1000,"seen_duration_ms":0},"classification":{"event_type":"ble_unknown_device","urgency":"yellow","observed_vs_inferred":"observed","reasons":["first sighting of this advertiser in the current tracking table","unknown device recorded as an observation only; not classified as suspicious"]},"confidence":"low"}
{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"walk-ble","monotonic_ms":10000,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"ble","band":"2.4GHz"},"measurements":{"address":"4a:11:22:33:44:55","address_type":"resolvable_private","rssi_dbm":-70,"connectable":false,"company_id":76,"manufacturer_data_hex":"121900deadbeef","payload_fingerprint":2362101850,"sightings":10,"first_seen_monotonic_ms":1000,"seen_duration_ms":9000},"classification":{"event_type":"ble_persistent_sighting","urgency":"yellow","observed_vs_inferred":"observed","reasons":["advertiser seen 10 times over 9000 ms in this session","persistence is recorded for later review; it does not by itself indicate tracking","advertiser uses a private random address, which may rotate; sighting history is kept per observed address"]},"confidence":"low"}
{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"walk-ble","monotonic_ms":14000,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"ble","band":"2.4GHz"},"measurements":{"address":"62:aa:bb:cc:dd:ee","address_type":"resolvable_private","rssi_dbm":-70,"connectable":false,"company_id":76,"manufacturer_data_hex":"121900deadbeef","payload_fingerprint":2362101850,"sightings":1,"first_seen_monotonic_ms":14000,"seen_duration_ms":0,"previous_address":"4a:11:22:33:44:55","shared_fp_addresses":2},"classification":{"event_type":"ble_addr_rotation_pattern","urgency":"yellow","observed_vs_inferred":"observed","reasons":["new address carries the same manufacturer/payload fingerprint 8ccad05a as 4a:11:22:33:44:55","1 other recent address(es) share this fingerprint","address rotation is normal for many BLE devices; pattern recorded for review, not a tracking accusation"]},"confidence":"low"}
~~~

### 7.5 `krestel-rf` — heartbeat

~~~json
{"schema_version":"1.0","sensor_id":"krestel-rf","session_id":"rf-1a2b3c4d","monotonic_ms":600000,"wall_time":null,"event_kind":"heartbeat","radio_context":{"radio":"system"},"measurements":{"uptime_ms":600000,"free_heap_bytes":212340,"dropped_count":0,"active_band":"ISM433","active_frequency_mhz":433.92,"sequential_sweep":true,"receive_only":true},"classification":{"event_type":"heartbeat","urgency":"green","observed_vs_inferred":"observed","reasons":["periodic sensor heartbeat"]},"confidence":"high"}
~~~

---

## 8. Untrusted input and JSON escaping

Wireless metadata (SSIDs, BLE names, vendor data, cellular text fields) is **attacker-controllable**
and must be treated as untrusted input by every downstream consumer.

**Producer (`krestel-rf` encoder):**
* Escapes `"`, `\`, and all control bytes (`< 0x20` and `0x7F`) using JSON short escapes or `\u00XX`.
* Passes valid multi-byte UTF-8 through unchanged; replaces invalid UTF-8 bytes with U+FFFD.
* Uses fixed-size buffers only; overlong strings are truncated (never overflow), and encoding
  fails cleanly if the output buffer is too small.
* Manufacturer data is emitted as hex (`manufacturer_data_hex`).

**Consumer (`kresteld`, dashboard):**
* Parse with a real JSON parser; never evaluate or interpolate raw lines.
* Store strings as-is (escaped form is transport only) and **HTML-escape on render**.
* Apply a restrictive Content Security Policy; serve capture downloads as attachments with
  `X-Content-Type-Options: nosniff`.
* Treat malformed lines as capture data to quarantine, not as a reason to drop the incident index.

---

## 9. Versioning

* `schema_version` is `MAJOR.MINOR`. Adding optional keys is a minor change; removing or
  redefining fields requires a major bump.
* Raw NDJSON lines are stored unchanged in capture files; SQLite holds the parsed index.


## 10. Optional `location` (additive, v1.0)

Any v1.0 event **may** carry a top-level `location` object. It is optional and may be omitted
or `null`. Adding it is a minor, backward-compatible change: consumers that do not know the
field must ignore it, and events without it stay valid. Sensors are not required to emit it;
`kresteld` or the dashboard may attach it later (for example from a manual stop label or an
optional phone-browser position).

| Key | Type | Description |
| :--- | :--- | :--- |
| `label` | string or `null` | Human stop or place label, e.g. `"Gate B12"`. Untrusted text; render as plain text. |
| `lat` | number or `null` | Latitude in decimal degrees, `-90` to `90`. `null` when only a label was recorded. |
| `lon` | number or `null` | Longitude in decimal degrees, `-180` to `180`. `null` when only a label was recorded. |
| `accuracy_m` | number or `null` | Estimated horizontal accuracy in meters, if known. |
| `source` | string | `manual` \| `phone_browser` \| `gps` |

A label-only location (`lat` and `lon` both `null`) is valid. Consumers must handle missing
coordinates gracefully: keep the stop in time order, but do not invent a map position for it.

```json
{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"rf-7c21d0e4","monotonic_ms":372000,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"ble","band":"2.4GHz"},"measurements":{"address":"4a:11:22:33:44:55","rssi_dbm":-74},"classification":{"event_type":"ble_unknown_device","urgency":"yellow","observed_vs_inferred":"observed","reasons":["first sighting of this advertiser in the current tracking table"]},"confidence":"low","location":{"label":"Airport Terminal A","lat":42.2162,"lon":-83.3554,"accuracy_m":40,"source":"manual"}}
```

Location never changes an event's urgency or confidence. Seeing the same device, network, or
cell at several stops is an observation to review, not proof of tracking.

### Privacy defaults

* Location pinning is optional. The dashboard offers `Off`, `Manual labels only`, and
  `Optional coordinates`.
* **Strip GPS coordinates on JSON export is ON by default.** When evidence is exported for
  sharing, `lat`, `lon`, and `accuracy_m` are removed (set to `null`) and the export records
  that coordinates were stripped. Stop labels are kept unless the user also turns pinning off.
* Raw capture files keep whatever was recorded; stripping applies to exported copies.


## Human-Facing Alert Headlines
The `classification.event_type` field stays exact for machines, logs, and baseline rules, while the LCD and dashboard render a plain-language headline scaled by `confidence`:

- **`low` / `medium`:** Cautious observation phrasing (e.g., `"Odd cell tower ID request"`, `"Repeated 433 MHz pattern"`, `"Unknown Bluetooth tracker"`).
- **`high`:** Blunt, plain-English callout with *"Likely"* (e.g., **`"Likely Stingray detected"`**, **`"Likely fake Wi-Fi attack"`**, **`"Likely Wi-Fi disconnect flood"`**).
- **`confirmed`:** Direct statement with no hedging (e.g., **`"Stingray detected"`**, **`"Fake Wi-Fi attack confirmed"`**, **`"Wi-Fi disconnect flood confirmed"`**).

The raw metrics, Urgency level, Confidence level, and contributing `reasons[]` stay attached underneath so the user always sees *why* it made that call.
