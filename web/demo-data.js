// Project Krestel dashboard - EXAMPLE DATA ONLY.
// Every value in this file is made up for previewing the dashboard offline.
// Nothing here was captured by a real radio. Live data will come from kresteld
// via GET /api/v1/session (see README.md).
(function () {
  "use strict";

  var SESSION = "walk-2026-12-23-airport";
  // Session starts 09:05:00 local (UTC-5) = 14:05:00Z, monotonic clock at 0.
  var START_UTC_MS = Date.UTC(2026, 11, 23, 14, 5, 0);
  var HOST_OFFSET = { "esp32-cc1101": 300000, "esp32-ble0": 300000, "krestel-rf": 300000 };

  function pad(n, w) { var s = String(n); while (s.length < w) s = "0" + s; return s; }
  function isoAt(ms) {
    var d = new Date(START_UTC_MS + ms);
    return d.getUTCFullYear() + "-" + pad(d.getUTCMonth() + 1, 2) + "-" + pad(d.getUTCDate(), 2) + "T" +
      pad(d.getUTCHours(), 2) + ":" + pad(d.getUTCMinutes(), 2) + ":" + pad(d.getUTCSeconds(), 2) + "." +
      pad(d.getUTCMilliseconds(), 3) + "Z";
  }

  // Build one NDJSON v1.0 event. ESP32 sensors keep their own boot clock and have
  // wall_time null, exactly as krestel-rf emits them.
  function ev(sensor, hostMs, kind, ctx, meas, type, urgency, ovi, reasons, conf) {
    var esp = Object.prototype.hasOwnProperty.call(HOST_OFFSET, sensor);
    return {
      schema_version: "1.0",
      sensor_id: sensor,
      session_id: esp ? "rf-7c21d0e4" : SESSION,
      monotonic_ms: esp ? hostMs - HOST_OFFSET[sensor] : hostMs,
      wall_time: esp ? null : isoAt(hostMs),
      event_kind: kind,
      radio_context: ctx,
      measurements: meas,
      classification: { event_type: type, urgency: urgency, observed_vs_inferred: ovi, reasons: reasons },
      confidence: conf
    };
  }

  var S = 1000, M = 60000;
  function t(min, sec, ms) { return min * M + (sec || 0) * S + (ms || 0); }

  var events = [];
  function add(e) { events.push(e); return e; }

  var lte = function (extra) { var c = { radio: "cellular", rat: "LTE", band: "B13" }; for (var k in extra) c[k] = extra[k]; return c; };

  // ---------------- Cellular (cell-diag0) ----------------
  add(ev("cell-diag0", t(0, 5), "observation", lte(),
    { serving_cell_id: 41203715, tac: 41200, pci: 311, earfcn: 5230, rsrp_dbm: -91.0, rsrq_db: -9.5, neighbor_cells: 6, direction: "downlink" },
    "cell_serving_cell", "green", "observed", ["attached to serving cell 41203715 (TAC 41200) at session start"], "high"));

  add(ev("cell-diag0", t(6, 40), "observation", lte(),
    { serving_cell_id: 41203715, previous_tac: 41200, tac: 41201, pci: 311, earfcn: 5230, rsrp_dbm: -93.5, rsrq_db: -10.0, neighbor_cells: 5 },
    "cell_tac_change", "green", "observed", ["tracking area code changed 41200 -> 41201 while walking through the terminal", "routine mobility update; recorded for context"], "high"));

  add(ev("cell-diag0", t(12, 18), "observation", lte(),
    { identity_requested: "imsi", request_message: "identity_request", prior_identity_in_use: "tmsi", serving_cell_id: 41203715, tac: 41201, pci: 311, earfcn: 5230, rsrp_dbm: -97.5, direction: "downlink" },
    "cell_identity_request_imsi", "orange", "observed",
    ["network requested permanent identity (IMSI) while a temporary identity (TMSI) was in use", "single indicator; surfaced immediately without waiting for corroboration", "no other unusual behavior seen from this cell before or after"], "low"));

  add(ev("cell-diag0", t(27, 2), "observation", lte(),
    { previous_serving_cell_id: 41203715, serving_cell_id: 41882004, tac: 41310, pci: 142, earfcn: 5230, rsrp_dbm: -86.0, rsrq_db: -8.0, neighbor_cells: 7 },
    "cell_serving_cell_change", "green", "observed", ["handover to serving cell 41882004 (TAC 41310)", "unfamiliar cells are not treated as suspicious on their own"], "high"));

  add(ev("cell-diag0", t(33, 51), "observation", lte(),
    { identity_requested: "imsi", request_message: "identity_request", prior_identity_in_use: "tmsi", serving_cell_id: 41899120, tac: 41310, pci: 207, earfcn: 5230, rsrp_dbm: -72.0, direction: "downlink" },
    "cell_identity_request_imsi", "orange", "observed",
    ["network requested permanent identity (IMSI) while a temporary identity (TMSI) was in use", "serving cell 41899120 is new in this session's baseline", "signal unusually strong for the surroundings (RSRP -72.0 dBm)"], "low"));
  add(ev("cell-diag0", t(33, 54), "observation", lte(),
    { cipher: "EEA0", integrity: "EIA2", previous_cipher: "EEA2", serving_cell_id: 41899120, tac: 41310, pci: 207, earfcn: 5230, rsrp_dbm: -71.5, direction: "downlink" },
    "cell_null_cipher", "orange", "observed",
    ["security mode selected null cipher EEA0 (no encryption)", "previous connection used EEA2", "single indicator recorded separately from the identity request"], "medium"));
  add(ev("cell-diag0", t(34, 7), "observation", { radio: "cellular", rat: "GSM", band: "GSM850" },
    { redirect_target_rat: "GSM", previous_rat: "LTE", serving_cell_id: 41899120, tac: 41310, rsrp_dbm: -70.0, direction: "downlink" },
    "cell_rat_downgrade", "orange", "observed",
    ["connection redirected from LTE to GSM (2G)", "downgrade happened 13 s after a null-cipher selection", "three separate indicators now line up on the same cell"], "medium"));
  add(ev("cell-diag0", t(34, 19), "observation", { radio: "cellular", rat: "GSM", band: "GSM850" },
    { release_cause: "abnormal", time_connected_ms: 12000, serving_cell_id: 41899120, rsrp_dbm: -74.0 },
    "cell_abrupt_release", "yellow", "observed", ["connection released abruptly after 12000 ms on GSM", "device re-selected LTE a few seconds later"], "low"));

  add(ev("cell-diag0", t(41, 10), "observation", lte(),
    { previous_serving_cell_id: 41882004, serving_cell_id: 41910551, tac: 41322, pci: 88, earfcn: 5230, rsrp_dbm: -89.0, rsrq_db: -9.0, neighbor_cells: 8 },
    "cell_serving_cell_change", "green", "observed", ["handover to serving cell 41910551 (TAC 41322)"], "high"));

  add(ev("cell-diag0", t(52, 30), "observation", lte(),
    { identity_requested: "imsi", request_message: "identity_request", prior_identity_in_use: "tmsi", serving_cell_id: 41930077, tac: 41322, pci: 355, earfcn: 5230, rsrp_dbm: -68.0, direction: "downlink" },
    "cell_identity_request_imsi", "red", "observed",
    ["network requested permanent identity (IMSI) while a temporary identity (TMSI) was in use", "cell 41930077 not present in any earlier baseline"], "low"));
  add(ev("cell-diag0", t(52, 33), "observation", lte(),
    { cipher: "EEA0", integrity: "EIA0", previous_cipher: "EEA2", serving_cell_id: 41930077, tac: 41322, pci: 355, earfcn: 5230, rsrp_dbm: -67.5, direction: "downlink" },
    "cell_null_cipher", "red", "observed", ["security mode selected null cipher EEA0 with null integrity EIA0", "previous connection used EEA2"], "medium"));
  add(ev("cell-diag0", t(52, 41), "observation", lte(),
    { identity_requested: "imei", request_message: "identity_request", prior_identity_in_use: "tmsi", serving_cell_id: 41930077, tac: 41322, pci: 355, earfcn: 5230, rsrp_dbm: -67.0, direction: "downlink" },
    "cell_identity_request_imei", "red", "observed", ["network requested the device hardware identity (IMEI)", "unusual outside of specific network procedures"], "medium"));
  add(ev("cell-diag0", t(53, 2), "observation", { radio: "cellular", rat: "GSM", band: "GSM850" },
    { redirect_target_rat: "GSM", previous_rat: "LTE", cipher: "A5/0", serving_cell_id: 41930077, rsrp_dbm: -66.0, direction: "downlink" },
    "cell_rat_downgrade", "red", "observed", ["redirected from LTE to GSM (2G)", "2G cipher selected was A5/0 (no encryption)"], "medium"));

  // ---------------- Wi-Fi (wifi-mon0) ----------------
  var wifi = function (ch) { var c = { radio: "wifi", band: "2.4GHz" }; if (ch) { c.channel = ch; c.frequency_mhz = 2407 + ch * 5; } return c; };

  add(ev("wifi-mon0", t(3, 12), "observation", wifi(6),
    { ssid: "DTW Free WiFi", bssid: "a4:2b:b0:11:22:33", rssi_dbm: -58, security: "wpa2-psk", vendor_oui: "a4:2b:b0", frame_type: "beacon" },
    "wifi_beacon", "green", "observed", ["beacon from airport network recorded in baseline"], "high"));

  add(ev("wifi-mon0", t(9, 44), "observation", wifi(1),
    { ssid: "<img src=x onerror=window.__xss=1>Free_Airport_WiFi", bssid: "5e:9c:10:aa:bb:01", rssi_dbm: -55, security: "open", frame_type: "beacon", vendor_oui: "5e:9c:10" },
    "wifi_unusual_ssid", "yellow", "observed",
    ["SSID contains characters that look like web markup; stored as plain text and shown escaped", "open network with a name imitating airport Wi-Fi", "single observation; kept visible for review"], "low"));

  add(ev("wifi-mon0", t(18, 5), "observation", wifi(6),
    { ssid: "Gate B12 Lounge", bssid: "3c:7a:aa:44:55:66", rssi_dbm: -63, security: "wpa2-psk", frame_type: "probe_request", probe_requests: 14 },
    "wifi_probe", "green", "observed", ["14 probe requests for a nearby lounge network"], "high"));

  add(ev("wifi-mon0", t(24, 30), "observation", wifi(11),
    { ssid: "Harbor Hotel Guest", bssid: "f0:9f:c2:77:88:99", rssi_dbm: -61, security: "wpa2-psk", deauth_frames: 9, disassoc_frames: 3, window_ms: 4000, reason_codes: [7, 7, 7], target: "broadcast" },
    "wifi_disconnect_frames", "yellow", "observed",
    ["9 deauthentication and 3 disassociation frames within 4000 ms", "frames addressed to broadcast on \"Harbor Hotel Guest\"", "repeated disconnects can also come from roaming or a busy access point"], "medium"));
  add(ev("wifi-mon0", t(24, 36), "observation", wifi(11),
    { ssid: "Harbor Hotel Guest", bssid: "f0:9f:c2:77:88:99", rssi_dbm: -60, security: "wpa2-psk", deauth_frames: 4, disassoc_frames: 1, window_ms: 3000, reason_codes: [7] },
    "wifi_disconnect_frames", "yellow", "observed", ["4 more deauthentication frames within 3000 ms, then traffic returned to normal"], "medium"));

  add(ev("wifi-mon0", t(37, 20), "observation", wifi(11),
    { ssid: "Harbor Hotel Guest", bssid: "f0:9f:c2:77:88:99", rssi_dbm: -66, security: "wpa2-psk", vendor_oui: "f0:9f:c2", frame_type: "beacon" },
    "wifi_beacon", "green", "observed", ["hotel network beacon matches baseline security (wpa2-psk)"], "high"));
  add(ev("wifi-mon0", t(38, 12), "observation", wifi(11),
    { ssid: "Harbor Hotel Guest", bssid: "02:1a:2b:3c:4d:5e", rssi_dbm: -41, security: "open", baseline_security: "wpa2-psk", matching_bssids: ["f0:9f:c2:77:88:99", "02:1a:2b:3c:4d:5e"], vendor_oui_match: false },
    "wifi_duplicate_ssid", "orange", "observed",
    ["SSID \"Harbor Hotel Guest\" advertised by 2 different BSSIDs", "security differs from baseline (open vs wpa2-psk)", "vendor OUI differs from baseline AP", "much stronger signal than the known hotel access point (-41 vs -66 dBm)"], "medium"));
  add(ev("wifi-mon0", t(38, 40), "observation", wifi(11),
    { ssid: "Harbor Hotel Guest", bssid: "02:1a:2b:3c:4d:5e", rssi_dbm: -40, security: "open", baseline_security: "wpa2-psk", matching_bssids: ["f0:9f:c2:77:88:99", "02:1a:2b:3c:4d:5e"], vendor_oui_match: false, deauth_frames: 6, window_ms: 5000 },
    "wifi_duplicate_ssid", "orange", "observed",
    ["copy of the hotel SSID still present 28 s later", "6 deauthentication frames seen from the direction of the duplicate BSSID"], "medium"));

  add(ev("wifi-mon0", t(47, 8), "observation", wifi(1),
    { ssid: "Downtown Coffee", bssid: "b8:27:eb:10:20:30", rssi_dbm: -52, security: "wpa2-psk", frame_type: "beacon" },
    "wifi_beacon", "green", "observed", ["cafe network beacon recorded"], "high"));

  // ---------------- Sub-GHz (esp32-cc1101) ----------------
  var sg = function (f, band) { return { radio: "subghz", frequency_mhz: f, band: band }; };
  add(ev("esp32-cc1101", t(0, 1), "status", sg(315.0, "ISM315"),
    { sequential_sweep: true, simultaneous_reception: false, sweep_cycle: 0 },
    "subghz_sweep_start", "green", "observed", ["sequential sweep started: 315 -> 433.92 -> 868 -> 915 MHz, one frequency at a time"], "high"));

  add(ev("esp32-cc1101", t(15, 22), "observation", sg(433.92, "ISM433"),
    { rssi_peak_dbm: -78.0, noise_floor_dbm: -102.0, elevation_db: 24.0, burst_ms: 11, repeats_in_window: 1, modulation: "ook", dwell_bursts: 1 },
    "subghz_burst", "yellow", "observed", ["single burst 24.0 dB above the local noise floor", "ordinary for a busy consumer band"], "low"));

  add(ev("esp32-cc1101", t(21, 9), "observation", sg(433.92, "ISM433"),
    { rssi_peak_dbm: -61.0, noise_floor_dbm: -101.0, elevation_db: 40.0, burst_ms: 6, repeats_in_window: 3, repeat_window_ms: 10000, modulation: "ook", timing_fingerprint: 2882343476, dwell_bursts: 3 },
    "subghz_repeated_pattern", "yellow", "observed",
    ["3 identical ook bursts (timing fingerprint abcd1234) within 10000 ms", "repeated pattern only; repetition alone does not establish an attack", "noise floor -101.0 dBm, peak -61.0 dBm, delta 40.0 dB, burst 6 ms, repeats 3", "433.92 MHz is a busy consumer band (weather stations, TPMS, doorbells, fobs); urgency capped at yellow"], "low"));

  add(ev("esp32-cc1101", t(44, 15), "observation", sg(315.0, "ISM315"),
    { rssi_peak_dbm: -70.5, noise_floor_dbm: -103.0, elevation_db: 32.5, burst_ms: 240, repeats_in_window: 1, modulation: "fsk", dwell_bursts: 1 },
    "subghz_burst", "yellow", "observed", ["240 ms FSK burst 32.5 dB above noise floor on 315 MHz", "single burst; recorded for later review"], "low"));

  add(ev("esp32-cc1101", t(56, 48), "observation", sg(915.0, "ISM915"),
    { rssi_peak_dbm: -66.0, noise_floor_dbm: -100.5, elevation_db: 34.5, burst_ms: 1850, modulation: "fsk", dwell_bursts: 1 },
    "subghz_sustained_carrier", "yellow", "observed", ["signal stayed up for 1850 ms on 915 MHz", "sustained carrier recorded; source unknown"], "low"));

  // ---------------- BLE (esp32-ble0) ----------------
  var ble = { radio: "ble", band: "2.4GHz" };
  add(ev("esp32-ble0", t(2, 30), "observation", ble,
    { address: "5c:aa:01:02:03:04", address_type: "public", rssi_dbm: -81, connectable: true, company_id: 6, manufacturer_data_hex: "0109", name: "Lounge Speaker", payload_fingerprint: 1190221, sightings: 1, first_seen_monotonic_ms: t(2, 30) - 300000, seen_duration_ms: 0 },
    "ble_unknown_device", "yellow", "observed", ["first sighting of this advertiser in the current tracking table", "unknown device recorded as an observation only; not classified as suspicious"], "low"));

  add(ev("esp32-ble0", t(11, 5), "observation", ble,
    { address: "4a:11:22:33:44:55", address_type: "resolvable_private", rssi_dbm: -70, connectable: false, company_id: 76, manufacturer_data_hex: "121900deadbeef", payload_fingerprint: 2362101850, sightings: 1, first_seen_monotonic_ms: t(11, 5) - 300000, seen_duration_ms: 0 },
    "ble_unknown_device", "yellow", "observed", ["first sighting of this advertiser in the current tracking table", "unknown device recorded as an observation only; not classified as suspicious"], "low"));
  add(ev("esp32-ble0", t(29, 14), "observation", ble,
    { address: "4a:11:22:33:44:55", address_type: "resolvable_private", rssi_dbm: -66, connectable: false, company_id: 76, manufacturer_data_hex: "121900deadbeef", payload_fingerprint: 2362101850, sightings: 10, first_seen_monotonic_ms: t(11, 5) - 300000, seen_duration_ms: 1089000 },
    "ble_persistent_sighting", "yellow", "observed",
    ["advertiser seen 10 times over 1089000 ms in this session", "persistence is recorded for later review; it does not by itself indicate tracking", "advertiser uses a private random address, which may rotate; sighting history is kept per observed address"], "low"));
  add(ev("esp32-ble0", t(49, 2), "observation", ble,
    { address: "4a:11:22:33:44:55", address_type: "resolvable_private", rssi_dbm: -72, connectable: false, company_id: 76, manufacturer_data_hex: "121900deadbeef", payload_fingerprint: 2362101850, sightings: 23, first_seen_monotonic_ms: t(11, 5) - 300000, seen_duration_ms: 2277000 },
    "ble_persistent_sighting", "yellow", "observed",
    ["advertiser seen 23 times over 2277000 ms across airport, hotel and downtown", "still an observation, not an accusation; compare with your own devices"], "low"));

  add(ev("esp32-ble0", t(40, 33), "observation", ble,
    { address: "62:aa:bb:cc:dd:ee", address_type: "resolvable_private", rssi_dbm: -64, connectable: false, company_id: 76, manufacturer_data_hex: "121900cafebabe", payload_fingerprint: 907711223, sightings: 1, first_seen_monotonic_ms: t(40, 33) - 300000, seen_duration_ms: 0, previous_address: "7d:20:31:42:53:64", shared_fp_addresses: 3 },
    "ble_addr_rotation_pattern", "orange", "observed",
    ["new address carries the same manufacturer/payload fingerprint 361b1a77 as 7d:20:31:42:53:64", "3 recent addresses share this fingerprint within 6 minutes", "rotation cadence is faster than typical for phones in the area", "address rotation is normal for many BLE devices; pattern recorded for review, not a tracking accusation"], "medium"));

  add(ev("esp32-ble0", t(58, 40), "observation", ble,
    { address: "c8:31:44:55:66:77", address_type: "public", rssi_dbm: -59, connectable: true, company_id: 117, name: "Watch", ad_rate_per_s: 9.4, baseline_ad_rate_per_s: 1.2 },
    "ble_ad_rate_spike", "yellow", "observed", ["advertisement rate 9.4 per second vs baseline 1.2 per second"], "medium"));


  // Extra sample sightings so the Map view can show things seen at several stops.
  // Still EXAMPLE DATA: fictional route, fictional devices.
  add(ev("esp32-ble0", t(4, 12), "observation", ble,
    { address: "4a:11:22:33:44:55", address_type: "resolvable_private", rssi_dbm: -74, connectable: false, company_id: 76, manufacturer_data_hex: "121900deadbeef", payload_fingerprint: 2362101850, sightings: 1, first_seen_monotonic_ms: t(4, 12) - 300000, seen_duration_ms: 0 },
    "ble_unknown_device", "yellow", "observed", ["first sighting of this advertiser in the current tracking table", "unknown device recorded as an observation only; not classified as suspicious"], "low"));
  add(ev("esp32-ble0", t(39, 26), "observation", ble,
    { address: "4a:11:22:33:44:55", address_type: "resolvable_private", rssi_dbm: -68, connectable: false, company_id: 76, manufacturer_data_hex: "121900deadbeef", payload_fingerprint: 2362101850, sightings: 16, first_seen_monotonic_ms: t(4, 12) - 300000, seen_duration_ms: 2114000 },
    "ble_persistent_sighting", "yellow", "observed",
    ["same advertiser heard again in the hotel lobby", "persistence is recorded for later review; it does not by itself indicate tracking", "could be your own gear or common travel gear"], "low"));

  add(ev("wifi-mon0", t(31, 40), "observation", wifi(6),
    { ssid: "DTW Free WiFi", bssid: "a4:2b:b0:11:22:33", rssi_dbm: -71, security: "wpa2-psk", vendor_oui: "a4:2b:b0", frame_type: "beacon" },
    "wifi_beacon", "green", "observed", ["airport network name heard again near the rideshare pickup", "same BSSID as the baseline airport network"], "high"));
  add(ev("wifi-mon0", t(50, 15), "observation", wifi(6),
    { ssid: "DTW Free WiFi", bssid: "7a:03:c1:90:12:34", rssi_dbm: -49, security: "open", baseline_security: "wpa2-psk", matching_bssids: ["a4:2b:b0:11:22:33", "7a:03:c1:90:12:34"], vendor_oui_match: false },
    "wifi_duplicate_ssid", "yellow", "observed",
    ["SSID \"DTW Free WiFi\" advertised by a different BSSID than the airport baseline", "open security where the baseline network uses wpa2-psk", "single observation downtown; kept for review, not proof of a copycat"], "low"));

  add(ev("cell-diag0", t(46, 20), "observation", lte(),
    { serving_cell_id: 41910551, tac: 41322, pci: 88, earfcn: 5230, rsrp_dbm: -84.0, rsrq_db: -8.5, neighbor_cells: 7 },
    "cell_serving_cell", "green", "observed", ["still on serving cell 41910551 (TAC 41322) while walking downtown", "recorded for context ahead of later cell changes"], "high"));
  add(ev("cell-diag0", t(51, 48), "observation", lte(),
    { previous_serving_cell_id: 41910551, serving_cell_id: 41930077, tac: 41322, pci: 355, earfcn: 5230, rsrp_dbm: -69.0, rsrq_db: -7.0, neighbor_cells: 3 },
    "cell_serving_cell_change", "green", "observed", ["handover to serving cell 41930077 (TAC 41322)", "unfamiliar cells are not treated as suspicious on their own"], "high"));

  // Keep events in time order (indexes are resolved after this point).
  events.sort(function (a, b) {
    var ha = a.sensor_id.indexOf("esp32") === 0 ? a.monotonic_ms + 300000 : a.monotonic_ms;
    var hb = b.sensor_id.indexOf("esp32") === 0 ? b.monotonic_ms + 300000 : b.monotonic_ms;
    return ha - hb;
  });

  // ---------------- Field bookmarks (manual button double-press) ----------------
  var bookmarks = [
    { host_ms: t(12, 40), label: "Felt odd at gate B12 - phone lost signal for a moment" },
    { host_ms: t(38, 30), label: "Hotel lobby, Wi-Fi kept asking me to reconnect" }
  ];

  // ---------------- Grouped incidents ----------------
  function ids(pred) { var out = []; events.forEach(function (e, i) { if (pred(e)) out.push(i); }); return out; }
  function byType() { var types = Array.prototype.slice.call(arguments); return function (e) { return types.indexOf(e.classification.event_type) >= 0; }; }

  var incidents = [
    {
      id: "inc-cell-confirmed", radio: "cellular", urgency: "red", confidence: "confirmed",
      event_type: "cell_imsi_catcher_correlated", observed_vs_inferred: "inferred",
      observation_match: { sensor: "cell-diag0", from: t(52, 0), to: t(54, 0) },
      reasons: [
        "permanent identity (IMSI) requested while a temporary identity was in use",
        "null cipher EEA0 and null integrity EIA0 selected",
        "device hardware identity (IMEI) requested",
        "redirected from LTE to GSM (2G) with cipher A5/0",
        "cell 41930077 absent from all earlier baselines, signal unusually strong (-68 dBm)",
        "EXAMPLE: marked Confirmed only because this is sample data standing in for authorized lab verification"
      ],
      place: "Downtown walk, 5th & Main",
      series: { kind: "cell", label: "Serving signal (RSRP)", unit: "dBm",
        points: [[-60, -90], [-40, -89], [-20, -84], [-10, -76], [0, -68], [11, -67.5], [32, -66], [50, -88], [70, -91]] }
    },
    {
      id: "inc-cell-likely", radio: "cellular", urgency: "orange", confidence: "high",
      event_type: "cell_imsi_catcher_correlated", observed_vs_inferred: "inferred",
      observation_match: { sensor: "cell-diag0", from: t(33, 0), to: t(35, 0) },
      reasons: [
        "permanent identity (IMSI) requested while a temporary identity was in use",
        "null cipher EEA0 selected 3 s later",
        "redirected from LTE to GSM (2G) after 13 s",
        "new serving cell 41899120 with unusually strong signal (-72 dBm)",
        "not independently verified; strong technical evidence only"
      ],
      place: "Airport pickup curb",
      series: { kind: "cell", label: "Serving signal (RSRP)", unit: "dBm",
        points: [[-60, -87], [-40, -86], [-20, -80], [-9, -72], [3, -71.5], [16, -70], [28, -74], [45, -89], [70, -90]] }
    },
    {
      id: "inc-wifi-copycat", radio: "wifi", urgency: "orange", confidence: "high",
      event_type: "wifi_duplicate_ssid", observed_vs_inferred: "inferred",
      observation_match: { sensor: "wifi-mon0", from: t(38, 0), to: t(39, 0) },
      reasons: [
        "SSID \"Harbor Hotel Guest\" advertised by 2 different BSSIDs",
        "duplicate is open; the known hotel access point uses wpa2-psk",
        "vendor OUI differs from the baseline access point",
        "duplicate is much stronger (-41 dBm) than the real hotel AP (-66 dBm)",
        "6 deauthentication frames seen near the duplicate"
      ],
      place: "Harbor Hotel lobby",
      series: { kind: "wifi", label: "Signal strength (RSSI)", unit: "dBm", legend: ["Known hotel AP", "Duplicate BSSID"],
        points: [[-60, -65, -0], [-40, -66, -0], [-20, -64, -44], [0, -66, -41], [20, -65, -40], [40, -67, -42], [60, -66, -45]] }
    },
    {
      id: "inc-ble-rotation", radio: "ble", urgency: "orange", confidence: "medium",
      event_type: "ble_addr_rotation_pattern", observed_vs_inferred: "observed",
      observation_match: { sensor: "esp32-ble0", from: t(40, 0), to: t(41, 0) },
      reasons: [
        "3 addresses shared one manufacturer/payload fingerprint within 6 minutes",
        "rotation cadence faster than typical for phones nearby",
        "address rotation is normal for many BLE devices; not a tracking accusation"
      ],
      place: "Hotel lobby to street",
      series: { kind: "ble", label: "Sightings per address", unit: "", bars: [["7d:20:31:42:53:64", 4], ["5f:90:81:72:63:54", 3], ["62:aa:bb:cc:dd:ee", 5]] }
    },
    {
      id: "inc-cell-odd-id", radio: "cellular", urgency: "orange", confidence: "low",
      event_type: "cell_identity_request_imsi", observed_vs_inferred: "observed",
      observation_match: { sensor: "cell-diag0", from: t(12, 0), to: t(13, 0) },
      reasons: [
        "permanent identity (IMSI) requested while a temporary identity (TMSI) was in use",
        "single indicator; surfaced immediately without waiting for corroboration",
        "no other unusual behavior seen from this cell"
      ],
      place: "Gate B12",
      series: { kind: "cell", label: "Serving signal (RSRP)", unit: "dBm",
        points: [[-60, -92], [-40, -93], [-20, -95], [0, -97.5], [20, -96], [40, -94], [60, -92]] }
    },
    {
      id: "inc-wifi-disconnect", radio: "wifi", urgency: "yellow", confidence: "medium",
      event_type: "wifi_disconnect_frames", observed_vs_inferred: "observed",
      observation_match: { sensor: "wifi-mon0", from: t(24, 0), to: t(25, 0) },
      reasons: [
        "13 deauthentication and 4 disassociation frames over about 7 s",
        "frames addressed to broadcast on \"Harbor Hotel Guest\"",
        "repeated disconnects can also come from roaming or a busy access point"
      ],
      place: "On the hotel shuttle",
      series: { kind: "count", label: "Disconnect frames per second", unit: "frames",
        bars: [["-3s", 0], ["-2s", 1], ["-1s", 0], ["0s", 5], ["+1s", 4], ["+2s", 3], ["+3s", 0], ["+4s", 3], ["+5s", 1], ["+6s", 0]] }
    },
    {
      id: "inc-ble-persistent", radio: "ble", urgency: "yellow", confidence: "low",
      event_type: "ble_persistent_sighting", observed_vs_inferred: "observed",
      observation_match: { sensor: "esp32-ble0", types: ["ble_persistent_sighting", "ble_unknown_device"], address: "4a:11:22:33:44:55" },
      reasons: [
        "same advertiser seen 23 times over about 38 minutes",
        "seen across the airport, hotel and downtown",
        "persistence is recorded for later review; it does not by itself indicate tracking"
      ],
      place: "Airport -> hotel -> downtown",
      series: { kind: "ble", label: "Signal strength at each sighting", unit: "dBm",
        points: [[0, -70], [4, -68], [9, -73], [13, -66], [18, -69], [22, -72], [27, -67], [31, -71], [38, -72]] }
    },
    {
      id: "inc-subghz-repeat", radio: "subghz", urgency: "yellow", confidence: "low",
      event_type: "subghz_repeated_pattern", observed_vs_inferred: "observed",
      observation_match: { sensor: "esp32-cc1101", from: t(21, 0), to: t(22, 0) },
      reasons: [
        "3 identical OOK bursts within 10 s on 433.92 MHz",
        "peak 40.0 dB above the local noise floor (-101.0 dBm)",
        "repeated pattern only; repetition alone does not establish an attack",
        "433.92 MHz is a busy consumer band (weather stations, TPMS, doorbells, fobs)"
      ],
      place: "Parking garage exit",
      series: { kind: "subghz", label: "Signal vs. noise floor", unit: "dBm", noise_floor_dbm: -101,
        points: [[0, -102], [1.2, -101], [2.0, -80], [2.2, -61], [2.5, -83], [3.0, -101], [4.4, -70], [4.6, -62], [4.9, -85], [5.4, -100], [6.8, -72], [7.0, -61], [7.3, -82], [8.0, -101], [10, -102]] }
    },
    {
      id: "inc-wifi-odd-name", radio: "wifi", urgency: "yellow", confidence: "low",
      event_type: "wifi_unusual_ssid", observed_vs_inferred: "observed",
      observation_match: { sensor: "wifi-mon0", from: t(9, 0), to: t(10, 0) },
      reasons: [
        "SSID contains characters that look like web markup; shown as plain text",
        "open network with a name imitating airport Wi-Fi",
        "single observation; kept visible for review"
      ],
      place: "Airport terminal A",
      series: { kind: "wifi", label: "Signal strength (RSSI)", unit: "dBm",
        points: [[-30, -70], [-15, -62], [0, -55], [15, -57], [30, -66], [45, -74]] }
    }
  ];

  incidents.forEach(function (inc) {
    var m = inc.observation_match;
    inc.observation_indexes = ids(function (e) {
      if (e.sensor_id !== m.sensor || e.event_kind !== "observation") return false;
      if (m.types && m.types.indexOf(e.classification.event_type) < 0) return false;
      if (m.address && e.measurements.address !== m.address) return false;
      var h = e.sensor_id.indexOf("esp32") === 0 ? e.monotonic_ms + 300000 : e.monotonic_ms;
      if (m.from !== undefined && (h < m.from || h > m.to)) return false;
      return true;
    });
    delete inc.observation_match;
  });

  // ---------------- Coverage ----------------
  // Wi-Fi: one single-channel radio hopping sequentially. Totals over the session.
  var wifiChannels = [
    { channel: 1, observed_s: 612, dwells: 2448, frames: 18422, priority: "high" },
    { channel: 2, observed_s: 151, dwells: 612, frames: 1204, priority: "low" },
    { channel: 3, observed_s: 149, dwells: 610, frames: 980, priority: "low" },
    { channel: 4, observed_s: 153, dwells: 615, frames: 1310, priority: "low" },
    { channel: 5, observed_s: 150, dwells: 608, frames: 1102, priority: "low" },
    { channel: 6, observed_s: 640, dwells: 2560, frames: 22150, priority: "high" },
    { channel: 7, observed_s: 148, dwells: 606, frames: 870, priority: "low" },
    { channel: 8, observed_s: 152, dwells: 611, frames: 1015, priority: "low" },
    { channel: 9, observed_s: 147, dwells: 604, frames: 799, priority: "low" },
    { channel: 10, observed_s: 150, dwells: 609, frames: 934, priority: "low" },
    { channel: 11, observed_s: 655, dwells: 2620, frames: 24980, priority: "high" },
    { channel: 12, observed_s: 0, dwells: 0, frames: 0, priority: "off" },
    { channel: 13, observed_s: 0, dwells: 0, frames: 0, priority: "off" }
  ];
  var subghz = [
    { frequency_mhz: 315.0, band: "ISM315", observed_s: 402, planned_dwell_ms: 300, occupancy_pct: 4.1, bursts: 38, noise_floor_dbm: -103.0 },
    { frequency_mhz: 433.92, band: "ISM433", observed_s: 1108, planned_dwell_ms: 800, occupancy_pct: 29.6, bursts: 612, noise_floor_dbm: -101.0 },
    { frequency_mhz: 868.0, band: "ISM868", observed_s: 396, planned_dwell_ms: 300, occupancy_pct: 2.3, bursts: 11, noise_floor_dbm: -104.0 },
    { frequency_mhz: 915.0, band: "ISM915", observed_s: 803, planned_dwell_ms: 600, occupancy_pct: 12.8, bursts: 204, noise_floor_dbm: -100.5 }
  ];
  var subghzGaps = [
    { from: 315.0, to: 433.92, gap_ms: 3, reason: "frequency_switch" },
    { from: 433.92, to: 868.0, gap_ms: 4, reason: "frequency_switch" },
    { from: 868.0, to: 915.0, gap_ms: 3, reason: "frequency_switch" },
    { from: 915.0, to: 315.0, gap_ms: 118, reason: "cycle_overrun" }
  ];


  // ---------------- Fictional sample route (EXAMPLE DATA, no GPS hardware) ----------------
  // Coordinates are made up for the preview. They do not describe a real trip.
  function loc(label, lat, lon, acc, source) {
    return { label: label, lat: lat, lon: lon, accuracy_m: acc, source: source || "manual" };
  }
  var AIRPORT_STOPS = [
    { id: "terminal-a", label: "Airport Terminal A", lat: 42.2162, lon: -83.3554, arrive_ms: t(0, 0), depart_ms: t(7, 30) },
    { id: "gate-b12", label: "Gate B12", lat: 42.2129, lon: -83.3491, arrive_ms: t(7, 30), depart_ms: t(20, 0) },
    { id: "shuttle", label: "Hotel shuttle", lat: null, lon: null, arrive_ms: t(20, 0), depart_ms: t(30, 0), label_only: true },
    { id: "rideshare", label: "Rideshare Pickup", lat: 42.2071, lon: -83.3530, arrive_ms: t(30, 0), depart_ms: t(36, 0) },
    { id: "hotel", label: "Hotel Lobby", lat: 42.3318, lon: -83.0466, arrive_ms: t(36, 0), depart_ms: t(45, 0) },
    { id: "fifth-main", label: "Downtown 5th & Main", lat: 42.3352, lon: -83.0498, arrive_ms: t(45, 0), depart_ms: t(61, 0) }
  ];
  function stopAt(stops, ms) {
    for (var i = 0; i < stops.length; i++) if (ms >= stops[i].arrive_ms && ms < stops[i].depart_ms) return stops[i];
    return ms < stops[0].arrive_ms ? stops[0] : stops[stops.length - 1];
  }
  function hostOf(e) { return e.sensor_id.indexOf("esp32") === 0 ? e.monotonic_ms + 300000 : e.monotonic_ms; }
  function tagLocations(list, stops, source) {
    list.forEach(function (e) {
      if (e.event_kind !== "observation" && e.event_kind !== "status") return;
      var st = stopAt(stops, hostOf(e));
      e.location = st.lat === null ? loc(st.label, null, null, null, "manual") : loc(st.label, st.lat, st.lon, source === "phone_browser" ? 25 : 40, source);
    });
  }
  tagLocations(events, AIRPORT_STOPS, "manual");
  bookmarks.forEach(function (b) {
    var st = stopAt(AIRPORT_STOPS, b.host_ms);
    b.location = loc(st.label, st.lat, st.lon, st.lat === null ? null : 40, "manual");
  });

  var airport = {
    is_example_data: true,
    schema_version: "1.0",
    session: {
      session_id: SESSION,
      title: "Airport & Downtown Walk - Sample Session",
      place: "Airport terminal, hotel, downtown",
      started_wall: isoAt(0),
      duration_ms: t(61, 0),
      clock_note: "Times shown in your local time zone."
    },
    host_clock_offsets_ms: HOST_OFFSET,
    events: events,
    incidents: incidents,
    bookmarks: bookmarks,
    route: {
      fictional: true,
      note: "Fictional sample route — no GPS hardware connected",
      stops: AIRPORT_STOPS
    },
    coverage: {
      session_duration_s: 3660,
      wifi: {
        profile: "default-priority (1, 6, 11 weighted)",
        sequential_hopping: true,
        simultaneous_channels: false,
        channels: wifiChannels,
        switch_gap_ms_avg: 13,
        switch_gaps: 14210,
        gap_total_s: 185,
        unmonitored_note: "Channels 12 and 13 were not in this profile, and 5 GHz was not covered by the 2.4 GHz adapter."
      },
      subghz: {
        sequential_sweep: true,
        simultaneous_reception: false,
        sweep_cycles: 1340,
        frequencies: subghz,
        gaps: subghzGaps,
        gap_total_s: 176
      }
    },
    sensors: [
      { sensor_id: "cell-diag0", radio: "cellular", name: "Cell", state: "ok", uptime_ms: t(61, 0), last_heartbeat_s_ago: 2, dropped_count: 0, observations: 13, note: "Qualcomm /dev/diag (LTE primary)" },
      { sensor_id: "wifi-mon0", radio: "wifi", name: "Wi-Fi", state: "ok", uptime_ms: t(60, 40), last_heartbeat_s_ago: 1, dropped_count: 3, observations: 9, note: "Passive monitor radio, sequential hops" },
      { sensor_id: "esp32-cc1101", radio: "subghz", name: "Sub-GHz", state: "ok", uptime_ms: t(56, 0), last_heartbeat_s_ago: 3, dropped_count: 0, observations: 4, note: "CC1101 receive-only, sequential sweep" },
      { sensor_id: "esp32-ble0", radio: "ble", name: "Bluetooth", state: "degraded", uptime_ms: t(56, 0), last_heartbeat_s_ago: 3, dropped_count: 7, observations: 7, note: "Passive BLE scan; 7 advertisements dropped from queue" }
    ],
    health: {
      battery_pct: 68,
      charging: false,
      soc_temp_c: 46.5,
      battery_temp_c: 33.0,
      storage: {
        incident_index_reserved_mb: 256,
        incident_index_used_mb: 38,
        capture_ring_limit_mb: 3072,
        capture_ring_used_mb: 2114,
        capture_files_rotated: 2
      },
      read_only: true
    },
    baseline_history: [
      { at_wall: isoAt(t(62, 10)), target: "Wi-Fi \"DTW Free WiFi\" (a4:2b:b0:11:22:33)", action: "Added to baseline", original: "green / high - recorded as known airport network", updated: "Treated as expected infrastructure", note: "Airport network seen every visit" },
      { at_wall: isoAt(t(64, 45)), target: "Sub-GHz 433.92 MHz burst", action: "Marked as expected", original: "yellow / low - subghz_burst", updated: "Expected: neighbor weather station", note: "Repeats every 48 s, same as last week" }
    ]
  };

  // A second, quieter sample session so the session picker has something to switch to.
  var cafe = JSON.parse(JSON.stringify(airport));
  cafe.session = {
    session_id: "walk-2026-12-22-cafe",
    title: "Cafe Afternoon - Sample Session",
    place: "Neighborhood cafe",
    started_wall: isoAt(-86400000),
    duration_ms: t(35, 0),
    clock_note: "Times shown in your local time zone."
  };
  var keepTypes = ["cell_serving_cell", "cell_serving_cell_change", "cell_tac_change", "wifi_beacon", "wifi_probe", "subghz_burst", "ble_unknown_device", "subghz_sweep_start"];
  var oldEvents = cafe.events;
  cafe.events = oldEvents.filter(function (e) { return keepTypes.indexOf(e.classification.event_type) >= 0; });
  cafe.events.forEach(function (e) { e.session_id = e.sensor_id.indexOf("esp32") === 0 ? e.session_id : cafe.session.session_id; });
  cafe.incidents = [];
  cafe.bookmarks = [{ host_ms: t(18, 5), label: "Sat down by the window" }];
  cafe.coverage.session_duration_s = 2100;
  cafe.sensors.forEach(function (s) { s.state = "ok"; s.dropped_count = 0; s.observations = cafe.events.filter(function (e) { return e.event_kind === "observation" && (e.sensor_id === s.sensor_id); }).length; });
  cafe.health.battery_pct = 91;
  cafe.baseline_history = [];


  // Quiet cafe route: fictional, and one stop is label-only.
  var CAFE_STOPS = [
    { id: "cafe-walk", label: "Walk to the cafe", lat: 42.3401, lon: -83.0602, arrive_ms: t(0, 0), depart_ms: t(8, 0) },
    { id: "cafe", label: "Neighborhood cafe", lat: 42.3412, lon: -83.0571, arrive_ms: t(8, 0), depart_ms: t(28, 0) },
    { id: "cafe-window", label: "Window seat", lat: null, lon: null, arrive_ms: t(28, 0), depart_ms: t(35, 0), label_only: true }
  ];
  cafe.events.forEach(function (e) { delete e.location; });
  tagLocations(cafe.events, CAFE_STOPS, "phone_browser");
  cafe.bookmarks.forEach(function (b) { b.location = loc("Neighborhood cafe", 42.3412, -83.0571, 30, "manual"); });
  cafe.route = { fictional: true, note: "Fictional sample route — no GPS hardware connected", stops: CAFE_STOPS };

  window.KRESTEL_DEMO = {
    is_example_data: true,
    sessions: [airport, cafe]
  };
})();
