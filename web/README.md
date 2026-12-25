# Project Krestel — local web dashboard

The post-field investigation dashboard for Project Krestel. It is meant to be served by
`kresteld` on the Orbic RC400L at `http://192.168.1.1:8080`, and it also opens standalone
with clearly labeled **example data** so you can preview it before the daemon exists.

> Alert early. Record everything observable. Preserve context. Investigate afterward.

## Files

| File | Purpose |
| :--- | :--- |
| `index.html` | Page shell, CSP meta tag, inline SVG icon sprite. No inline scripts, styles or handlers. |
| `styles.css` | Dark theme (default) and light theme, mobile-first, responsive down to 390 px wide. |
| `app.js` | Vanilla ES2020 UI: views, filters, inspection drawer, SVG charts, local preview annotations. |
| `demo-data.js` | Example dataset (`is_example_data: true`): "Airport & Downtown Walk - Sample Session" and a quiet "Cafe Afternoon" session. |
| `favicon.svg` | Local icon. |
| `serve-preview.py` | Optional local preview server that sends the same CSP as an HTTP header. |

## Preview locally

Easiest: open `index.html` directly in a browser (double-click). It falls back to example data.

Or serve it with headers like the device would:

```bash
cd project-krestel/web
python3 serve-preview.py 8080
# then open http://127.0.0.1:8080/
```

Views: **Overview** (all-around status, four radio cards, callouts), **Timeline**
(grouped incidents / all raw observations / field bookmarks, with radio, urgency,
confidence and search filters), **Coverage** (Wi-Fi channel dwell and gaps, Sub-GHz
sequential sweep, sensor health), **Baselines & Pocket** (baseline change history,
battery, temperatures, storage). Click any incident or observation to open the
inspection drawer. **Config** (device nickname, look, alert profile,
radio monitoring toggles, passive tuning, storage) is the fifth tab.

## Radio pages

Clicking a card under **Your four radios** on Overview opens that radio's own page:
`#radio:cell`, `#radio:wifi`, `#radio:subghz`, `#radio:ble`. Each page has a
`← Overview` link, a switcher to flip between the four radios, a status pill
(Alive / Degraded / Paused in config), and **View in Timeline** (filtered to that radio)
and **Tune in Config** (jumps to that radio's tuning card) buttons. Below that are a
health strip (sensor ID, uptime, last heartbeat, observations, dropped events,
listening or paused), a radio-specific snapshot with inline SVG visuals, and recent
sightings and alerts plus all raw observations for that radio. Any row opens the
inspection drawer.

## Config tab (`#config`)

Everything on Config is a **local preview**: settings are saved in this browser's
`localStorage` under `krestel.config.preview.v1` and update the UI live. Nothing is sent
to the device. The page says: "Saved in this browser (preview). On the real hotspot this
writes only safe passive settings."

* **Device identity & look**: nickname (max 28 characters, rendered as plain text, shown
  in the header and on the Overview card), theme (Dark / Light), accent color
  (Teal default, Blue, Amber, Purple, via `data-accent` on `<html>`), alert profile
  (Quiet Travel / Balanced / Aggressive Field, each with a plain description),
  stealth mode for the pocket LCD, and auto-bookmark Red alerts.
* **Locked receive-only guarantees**: disabled switches for Receive-Only Lock (ON, locked
  in firmware), Sub-GHz Transmit (removed from build), BLE Active Scanning (OFF, locked
  passive) and USB Command Interface (disabled, one-way out). Config can turn passive
  listening on or off per radio; it can never unlock transmit or attack features.
* **Radio monitoring**: separate on/off toggles for Cell, Wi-Fi, Sub-GHz and Bluetooth.
  A radio that is off shows **Paused in config** on its Overview card and radio page,
  and its recorded history stays visible.
* **Passive tuning**: Cell (LTE primary locked on, 2G/3G fallback watch, single-indicator
  early warnings), Wi-Fi (channel profile, dwell 100-1000 ms), Sub-GHz (bands 315 /
  433.92 / 868 / 915 MHz, dwell 150-1500 ms, 433.92 MHz sensitivity), Bluetooth
  (persistence window, address-rotation tracking, ad-rate spike watch). Each card has an
  anchor: `#config:cell`, `#config:wifi`, `#config:subghz`, `#config:ble`.
* **Storage, retention & backup**: raw capture ring buffer limit (512-3072 MB; the
  reserved incident index is never touched by rollover), retention (3/7/14/30 days),
  **Export Config JSON** (downloads `krestel-config.json`) and **Reset Config to
  Defaults** (two-click inline confirm).

Stored values are validated field by field when loaded; unknown or out-of-range values
fall back to defaults.

### Preview config JSON format

```json
{
  "format": "krestel-config-preview",
  "version": 1,
  "local_preview": true,
  "note": "Saved in this browser (preview). On the real hotspot this writes only safe passive settings. Receive-only locks are fixed in firmware and are not configurable.",
  "exported_wall": "2026-12-24T16:57:10.374Z",
  "locked_receive_only": { "rx_lock": true, "subghz_tx_compiled": false, "ble_active_scan": false, "serial_rx_disabled": true },
  "config": {
    "version": 1,
    "nickname": "Krestel",
    "accent": "teal",
    "alert_profile": "aggressive",
    "stealth_mode": false,
    "auto_bookmark_red": true,
    "modules": { "cellular": true, "wifi": true, "subghz": true, "ble": true },
    "cell": { "watch_2g3g": true, "single_indicator_warnings": true },
    "wifi": { "profile": "weighted_1_6_11", "dwell_ms": 250 },
    "subghz": { "bands": { "315": true, "433.92": true, "868": true, "915": true }, "dwell_ms": 600, "sensitivity_433": "low_moderate" },
    "ble": { "persistence_min": 30, "track_rotation": true, "ad_rate_watch": true },
    "storage": { "ring_limit_mb": 2048, "retention_days": 14 }
  }
}
```

Allowed values: `accent` teal | blue | amber | purple; `alert_profile` quiet | balanced |
aggressive; `wifi.profile` weighted_1_6_11 | all_equal | only_1_6_11;
`subghz.sensitivity_433` extra_quiet | low_moderate | curious; `ble.persistence_min`
15 | 30 | 60 | 240; `storage.retention_days` 3 | 7 | 14 | 30. The locked receive-only
fields are informational only and are not settings.

## Alert model shown in the UI

Urgency and Confidence are always shown as two separate pills with different shapes:

* **Urgency** (solid tinted rectangle with a bar): Green, Yellow, Orange, Red.
  Red means "immediate investigation recommended", not automatically a confirmed attack.
* **Confidence** (dashed capsule with a diamond): Low, Medium, High, Confirmed.

Headlines follow the blunt headline rule from `PROJECT_KRESTEL.md` / `docs/event-schema.md`:

| Confidence | Wording | Examples |
| :--- | :--- | :--- |
| Low / Medium | Cautious, plain | "Odd cell tower ID request", "433.92 MHz repeated pattern", "Unfamiliar Bluetooth tracker nearby" |
| High | Blunt, with "Likely" | "Likely Stingray detected", "Likely fake Wi-Fi copycat" |
| Confirmed | Straight statement | "Stingray detected" |

The machine `event_type`, both pills, and the `reasons[]` behind the call are always shown underneath.

## Security

* **Restrictive CSP**: `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none';`
  in a meta tag (and as a header from `serve-preview.py`; `kresteld` should send it too, plus `frame-ancestors 'none'`).
* **No external dependencies**: no CDN scripts, fonts or icons. System font stack and inline SVG only.
* **XSS-safe rendering**: all wireless metadata (SSIDs, BLE names, reasons, addresses) is inserted
  with `textContent` / DOM node creation. `innerHTML`, `outerHTML`, `insertAdjacentHTML`,
  `document.write` and `eval` are not used. The example data includes the hostile SSID
  `<img src=x onerror=window.__xss=1>Free_Airport_WiFi`; it is displayed as plain text and does not execute.
* **Read-only by default**: the page only performs `GET` requests. It never associates with a
  network, probes anything, or writes to the device. "Mark as expected", "Save for later research"
  and field notes are stored only in the browser's `localStorage` and labeled "local preview".
  Marking something expected adds a logged entry to baseline history and never changes the
  original urgency/confidence shown.
* **Evidence download**: "Download JSON evidence" builds a JSON file in the browser and downloads
  it as an attachment. Nothing is uploaded.

## Data loading

On load, `app.js` requests `GET /api/v1/session`. If the request fails, returns a non-2xx status,
returns no content, or returns something that is not a session payload, it falls back to
`demo-data.js` and shows the **Example data** banner. When opened from `file://` it skips the
request and uses example data directly.

## Future `kresteld` API contract

All responses are JSON, same-origin, read-only.

### `GET /api/v1/session`

Returns either one session object or `{ "sessions": [ ... ] }`. Set `is_example_data: false`
(or omit it) for real captures.

```json
{
  "is_example_data": false,
  "schema_version": "1.0",
  "session": {
    "session_id": "walk-2026-12-24-a",
    "title": "Evening walk",
    "place": "Downtown",
    "started_wall": "2026-12-24T23:05:00.000Z",
    "duration_ms": 3660000
  },
  "host_clock_offsets_ms": { "esp32-cc1101": 300000, "esp32-ble0": 300000, "krestel-rf": 300000 },
  "events": [ /* NDJSON v1.0 event objects, see docs/event-schema.md */ ],
  "incidents": [
    {
      "id": "inc-1",
      "radio": "cellular",
      "urgency": "orange",
      "confidence": "high",
      "event_type": "cell_imsi_catcher_correlated",
      "observed_vs_inferred": "inferred",
      "observation_indexes": [4, 5, 6],
      "reasons": ["..."],
      "place": "optional plain text",
      "series": { "kind": "cell", "label": "Serving signal (RSRP)", "unit": "dBm", "points": [[-60, -87], [0, -72]] }
    }
  ],
  "bookmarks": [ { "host_ms": 760000, "label": "Phone lost signal" } ],
  "coverage": {
    "session_duration_s": 3660,
    "wifi": { "profile": "default-priority", "channels": [ { "channel": 1, "observed_s": 612, "dwells": 2448, "frames": 18422, "priority": "high" } ], "switch_gaps": 14210, "switch_gap_ms_avg": 13, "gap_total_s": 185, "unmonitored_note": "" },
    "subghz": { "sweep_cycles": 1340, "frequencies": [ { "frequency_mhz": 433.92, "band": "ISM433", "observed_s": 1108, "occupancy_pct": 29.6, "bursts": 612, "noise_floor_dbm": -101.0 } ], "gaps": [ { "from": 315.0, "to": 433.92, "gap_ms": 3, "reason": "frequency_switch" } ], "gap_total_s": 176 }
  },
  "sensors": [ { "sensor_id": "cell-diag0", "radio": "cellular", "name": "Cell", "state": "ok", "uptime_ms": 3660000, "last_heartbeat_s_ago": 2, "dropped_count": 0, "observations": 13, "note": "" } ],
  "health": { "battery_pct": 68, "charging": false, "soc_temp_c": 46.5, "battery_temp_c": 33.0, "storage": { "incident_index_reserved_mb": 256, "incident_index_used_mb": 38, "capture_ring_limit_mb": 3072, "capture_ring_used_mb": 2114, "capture_files_rotated": 2 } },
  "baseline_history": [ { "at_wall": "2026-12-24T00:07:10.000Z", "target": "...", "action": "Added to baseline", "original": "...", "updated": "...", "note": "" } ]
}
```

Notes:

* `events` keep the NDJSON v1.0 envelope exactly (`schema_version`, `sensor_id`, `session_id`,
  `monotonic_ms`, `wall_time`, `event_kind`, `radio_context`, `measurements`, `classification`, `confidence`).
* `host_clock_offsets_ms` maps ESP32 sensor clocks onto the host monotonic clock for ordering.
* `observation_indexes` point into `events`.
* `series` is optional chart data: `points` of `[seconds_from_event, value]` (or `[t, a, b]` with
  `legend` for two lines), or `bars` of `[label, value]`. Optional `noise_floor_dbm` draws the noise floor.
* `sensors[].state`: `ok`, `degraded`, or `missing`.

### Planned write endpoints (not used yet)

The dashboard is read-only today. If feedback is later persisted on the device, it should use
explicit, separately authorized endpoints such as `POST /api/v1/annotations` and
`POST /api/v1/baselines`, with CSRF protection, and every baseline change appended to history.
Config changes would likewise need their own authorized endpoint that accepts only the
safe passive settings listed above and rejects anything touching the receive-only locks.
Capture downloads should be served with `Content-Disposition: attachment` and
`X-Content-Type-Options: nosniff`.

## Status

* Built and tested in headless Chrome against `serve-preview.py`: no console errors, no CSP
  violations, hostile SSID and a hostile device nickname rendered as text. Radio pages and the Config tab
  are local-preview only.
* Not yet wired to a live `kresteld` (the daemon does not exist yet), and not yet served from a real RC400L.

## Map tab (`#map`)

An offline travel map drawn with inline SVG only (no map tiles, no network requests).

* Session stops are joined in travel order by a route line. Stops recorded with only a label
  (no coordinates) stay in the stop list marked "Label only" and are not given a made-up position.
* Pins are colored by Urgency (Red / Orange / Yellow / Green), plus bookmarks and manual pins.
  Clicking or pressing Enter on a pin opens the inspection drawer.
* Filters: Radio (All, Cell, Wi-Fi, Sub-GHz, BLE), Urgency, and the "Show route line" and
  "Highlight repeat trail" toggles.
* **Seen across multiple stops** is computed from the session: any Bluetooth address, Wi-Fi name,
  or cell ID observed at two or more distinct stops, with stop count, time span, and approximate
  straight-line distance (Haversine). Clicking an item highlights its trail on the map; **Details**
  opens the drawer. Being seen at several stops does not prove tracking.
* **Drop a pin here** saves a manual field pin in this browser only (`krestel.pins.preview.v1`).
  Labels are shown with `textContent`.
* Sample sessions use a clearly labeled fictional route ("Fictional sample route — no GPS hardware connected").

## Location & Privacy (Config)

* **Location pinning mode**: Off, Manual labels only (stop strip in travel order), or Optional coordinates.
* **Strip GPS coordinates on JSON export**: ON by default. Evidence downloads then set `lat`, `lon`,
  and `accuracy_m` to `null`, keep stop labels, and record `location_privacy.coordinates_stripped: true`.
* **Clear saved preview pins** removes manual pins after an inline confirmation.
