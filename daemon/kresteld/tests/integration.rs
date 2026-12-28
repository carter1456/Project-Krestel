//! Integration tests for kresteld: all four stages, storage rotation, alerts, HTTP.

use kresteld::acquisition::{parse_event_line, Acquisition, Acquired, Confidence, Urgency, DEFAULT_MAX_LINE_BYTES};
use kresteld::alerts::{base_pattern, AlertConfig, AlertEngine, AlertInput, Profile, StepKind};
use kresteld::classification::headline;
use kresteld::detection::{detect, family_for, Family, LockReport, lock_report};
use kresteld::http_api::{dashboard_session, route, CSP};
use kresteld::incidents::{Correlator, Member};
use kresteld::json::Json;
use kresteld::pipeline::{Pipeline, PipelineConfig};
use kresteld::storage::{is_capture_name, rotate_captures, Store};
use kresteld::sqlite::Value;
use std::fs;
use std::io::{BufReader, Cursor, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static N: AtomicU64 = AtomicU64::new(0);

fn tmpdir(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("kresteld-test-{}-{}-{}", tag, std::process::id(), n));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/replay-travel.ndjson")
}

const CELL_LOW: &str = r#"{"schema_version":"1.0","sensor_id":"cell-diag0","session_id":"s","monotonic_ms":1000,"wall_time":"2026-12-24T15:31:04.233Z","event_kind":"observation","radio_context":{"radio":"cellular","rat":"LTE"},"measurements":{"identity_requested":"imsi"},"classification":{"event_type":"cell_identity_request_imsi","urgency":"orange","observed_vs_inferred":"observed","reasons":["imsi requested"]},"confidence":"low"}"#;

#[test]
fn acquisition_accepts_doc_examples_and_rejects_bad_lines() {
    let text = fs::read_to_string(fixture()).unwrap();
    let mut acq = Acquisition::new(BufReader::new(Cursor::new(text.into_bytes())), DEFAULT_MAX_LINE_BYTES);
    let mut ok = 0;
    let mut bad = 0;
    while let Some(item) = acq.next().unwrap() {
        match item {
            Acquired::Event(_) => ok += 1,
            Acquired::Rejected { .. } => bad += 1,
            Acquired::Blank => {}
        }
    }
    assert_eq!(ok, 9);
    assert_eq!(bad, 4);
    assert_eq!(acq.stats.parse_errors, 4);

    assert!(parse_event_line(CELL_LOW).is_ok());
    let missing = CELL_LOW.replace("\"sensor_id\":\"cell-diag0\",", "");
    assert!(parse_event_line(&missing).unwrap_err().reason.contains("sensor_id"));
    let bad_conf = CELL_LOW.replace("\"confidence\":\"low\"", "\"confidence\":\"sure\"");
    assert!(parse_event_line(&bad_conf).is_err());
    let bad_urg = CELL_LOW.replace("\"urgency\":\"orange\"", "\"urgency\":\"purple\"");
    assert!(parse_event_line(&bad_urg).is_err());
    assert!(parse_event_line("[1,2,3]").is_err());
    assert!(parse_event_line("{").is_err());
}

#[test]
fn oversize_line_is_counted_and_next_line_still_parses() {
    let mut data = Vec::new();
    data.extend_from_slice(CELL_LOW.as_bytes());
    data.push(b'\n');
    data.extend(std::iter::repeat(b'x').take(5000));
    data.push(b'\n');
    data.extend_from_slice(CELL_LOW.as_bytes());
    data.push(b'\n');
    data.extend_from_slice(&[0xff, 0xfe, b'\n']);
    let mut acq = Acquisition::new(BufReader::new(Cursor::new(data)), 2048);
    let mut kinds = Vec::new();
    while let Some(item) = acq.next().unwrap() {
        kinds.push(match item {
            Acquired::Event(_) => "event",
            Acquired::Rejected { reject, .. } if reject.oversize => "oversize",
            Acquired::Rejected { .. } => "rejected",
            Acquired::Blank => "blank",
        });
    }
    assert_eq!(kinds, vec!["event", "oversize", "event", "rejected"]);
    assert_eq!(acq.stats.parse_errors, 2);
    assert_eq!(acq.stats.oversize_lines, 1);
}

#[test]
fn detection_preserves_low_confidence_and_wording_rules() {
    let ev = parse_event_line(CELL_LOW).unwrap();
    let d = detect(&ev, ev.monotonic_ms);
    assert!(d.alertable, "single low-confidence indicator must be surfaced");
    assert_eq!(d.urgency, Urgency::Orange);
    assert_eq!(d.confidence, Confidence::Low);
    assert_eq!(d.family, Family::CellOther);
    assert!(d.notes.iter().any(|n| n.contains("does not identify an interception system")));

    let sub = r#"{"schema_version":"1.0","sensor_id":"esp32-cc1101","session_id":"s","monotonic_ms":10,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"subghz","frequency_mhz":433.92},"measurements":{"repeats_in_window":3},"classification":{"event_type":"subghz_repeated_pattern","urgency":"orange","observed_vs_inferred":"observed","reasons":["repeats"]},"confidence":"medium"}"#;
    let ev = parse_event_line(sub).unwrap();
    let d = detect(&ev, 10);
    assert_eq!(d.family, Family::SubghzRepeated);
    assert_eq!(d.urgency, Urgency::Yellow, "433.92 MHz capped at yellow");
    assert!(d.notes.iter().any(|n| n.contains("repeated pattern")));
    assert!(!d.notes.iter().any(|n| n.to_lowercase().contains("replay attack")));
    let h = headline(d.family, &ev.event_type, d.confidence, &ev);
    assert_eq!(h, "Repeated 433.92 MHz pattern");

    let ble = r#"{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"s","monotonic_ms":10,"wall_time":null,"event_kind":"observation","radio_context":{"radio":"ble"},"measurements":{"address":"4a:11:22:33:44:55"},"classification":{"event_type":"ble_unknown_device","urgency":"yellow","observed_vs_inferred":"observed","reasons":["first sighting"]},"confidence":"low"}"#;
    let ev = parse_event_line(ble).unwrap();
    let d = detect(&ev, 10);
    assert_eq!(family_for(&ev), Family::BleUnknown);
    assert!(d.alertable);
    assert!(d.notes.iter().any(|n| n.contains("not classified as tracking")));
    assert_eq!(headline(d.family, &ev.event_type, Confidence::High, &ev), "Unfamiliar Bluetooth device seen clearly");
    assert!(!headline(d.family, &ev.event_type, Confidence::Confirmed, &ev).to_lowercase().contains("track"));
}

#[test]
fn blunt_headlines_follow_confidence_not_urgency() {
    let ev = parse_event_line(CELL_LOW).unwrap();
    assert_eq!(headline(Family::CellOther, "cell_identity_request_imsi", Confidence::Low, &ev), "Unusual cellular identity request");
    assert_eq!(headline(Family::CellOther, "cell_identity_request_imsi", Confidence::Medium, &ev), "Unusual cellular identity request");
    assert_eq!(headline(Family::Stingray, "cell_imsi_catcher_correlated", Confidence::High, &ev), "Likely Stingray detected");
    assert_eq!(headline(Family::Stingray, "cell_imsi_catcher_correlated", Confidence::Confirmed, &ev), "Stingray detected");
    assert_eq!(headline(Family::WifiCopycat, "wifi_duplicate_ssid", Confidence::High, &ev), "Likely fake Wi-Fi copycat");
    assert_eq!(headline(Family::WifiDisconnect, "wifi_deauth_flood", Confidence::High, &ev), "Likely Wi-Fi disconnect flood");
    assert_eq!(headline(Family::WifiDisconnect, "wifi_deauth_flood", Confidence::Confirmed, &ev), "Wi-Fi disconnect flood confirmed");
    assert_eq!(headline(Family::BleUnknown, "ble_unknown_device", Confidence::Low, &ev), "Unfamiliar Bluetooth device");

    // Red + Low stays cautious; Green + Confirmed is still blunt. Axes are independent.
    assert_eq!(headline(Family::Stingray, "cell_identity_request_imsi", Confidence::Low, &ev), "Odd cell tower ID request");
    let green_confirmed = headline(Family::Stingray, "cell_imsi_catcher_correlated", Confidence::Confirmed, &ev);
    assert_eq!(green_confirmed, "Stingray detected");
}


#[test]
fn receive_only_lock_report_requires_every_safe_field() {
    let make_event = |measurements: &str| {
        let line = format!(
            r#"{{"schema_version":"1.0","sensor_id":"krestel-rf","session_id":"s","monotonic_ms":10,"wall_time":null,"event_kind":"heartbeat","radio_context":{{"radio":"status"}},"measurements":{},"classification":{{"event_type":"heartbeat","urgency":"green","observed_vs_inferred":"observed","reasons":[]}},"confidence":"high"}}"#,
            measurements
        );
        parse_event_line(&line).unwrap()
    };

    let complete = make_event(r#"{"rx_lock":true,"serial_rx_disabled":true,"ble_active_scan":false,"subghz_tx_compiled":false}"#);
    assert_eq!(lock_report(&complete), LockReport::Locked);
    assert!(!detect(&complete, 10).alertable);

    let partial = make_event(r#"{"rx_lock":true}"#);
    assert!(matches!(lock_report(&partial), LockReport::Incomplete(_)));
    let partial_detection = detect(&partial, 10);
    assert!(partial_detection.alertable, "incomplete lock status must not be suppressed as a routine heartbeat");
    assert_eq!(partial_detection.urgency, Urgency::Orange);
    assert!(!partial_detection.routine);

    let unsafe_report = make_event(r#"{"rx_lock":false,"serial_rx_disabled":true,"ble_active_scan":false,"subghz_tx_compiled":false}"#);
    assert!(matches!(lock_report(&unsafe_report), LockReport::Unlocked(_)));
    assert!(detect(&unsafe_report, 10).alertable);

    let malformed = make_event(r#"{"rx_lock":"true","serial_rx_disabled":true,"ble_active_scan":false,"subghz_tx_compiled":false}"#);
    assert!(matches!(lock_report(&malformed), LockReport::Incomplete(_)));
    assert!(detect(&malformed, 10).alertable);

    let absent = make_event("{}");
    assert_eq!(lock_report(&absent), LockReport::NotReported);
    assert!(detect(&absent, 10).alertable);
}

fn member(id: i64, t: u64, radio: &str, urg: Urgency, conf: Confidence, family: Family, et: &str, headline: &str) -> Member {
    Member {
        observation_id: id,
        host_ms: t,
        radio: radio.into(),
        sensor_id: radio.into(),
        event_type: et.into(),
        family,
        urgency: urg,
        confidence: conf,
        headline: headline.into(),
    }
}

#[test]
fn correlation_window_requires_same_radio_and_session() {
    let mut c = Correlator::new(15_000);
    c.add("s", member(1, 100_000, "cellular", Urgency::Orange, Confidence::Low, Family::Stingray, "cell_identity_request_imsi", "Odd cell tower ID request"));
    c.add("s", member(2, 110_000, "wifi", Urgency::Orange, Confidence::Medium, Family::WifiCopycat, "wifi_duplicate_ssid", "Odd Wi-Fi network with a matching name"));
    c.add("s", member(3, 200_000, "ble", Urgency::Yellow, Confidence::Low, Family::BleUnknown, "ble_unknown_device", "Unfamiliar Bluetooth device"));
    c.add("other", member(4, 101_000, "cellular", Urgency::Red, Confidence::High, Family::Stingray, "cell_imsi_catcher_correlated", "Likely Stingray detected"));
    assert_eq!(c.incidents().len(), 4, "time proximity across radios or sessions is not causal evidence");
    assert_eq!(c.incidents()[0].members, vec![1]);
    assert_eq!(c.incidents()[1].members, vec![2]);
    assert_eq!(c.incidents()[2].members, vec![3]);
    assert_eq!(c.incidents()[3].members, vec![4]);
    assert!(c.incidents().iter().all(|incident| incident.radios.len() == 1));

    // Same-radio observations in the same session and time window still group.
    let mut c = Correlator::new(15_000);
    c.add("s", member(5, 100_000, "wifi", Urgency::Orange, Confidence::Low, Family::WifiCopycat, "wifi_duplicate_ssid", "Odd Wi-Fi network"));
    c.add("s", member(6, 110_000, "wifi", Urgency::Yellow, Confidence::Medium, Family::WifiOther, "wifi_unusual_beacon", "Unusual Wi-Fi beacon"));
    assert_eq!(c.incidents().len(), 1);
    let grouped = &c.incidents()[0];
    assert_eq!(grouped.members, vec![5, 6]);
    assert_eq!(grouped.urgency, Urgency::Orange);
    assert_eq!(grouped.confidence, Confidence::Medium);

    let mut c = Correlator::new(5_000);
    c.add("s", member(1, 0, "wifi", Urgency::Yellow, Confidence::Low, Family::WifiOther, "a", "A"));
    c.add("s", member(2, 6_000, "wifi", Urgency::Yellow, Confidence::Low, Family::WifiOther, "b", "B"));
    assert_eq!(c.incidents().len(), 2, "outside the window stays separate");
}

#[test]
fn sqlite_wal_batch_and_baseline_history_preserves_original() {
    let dir = tmpdir("store");
    let mut store = Store::open(&dir).unwrap();
    assert_eq!(store.journal_mode().to_lowercase(), "wal");
    assert!(store.foreign_keys_on());
    let cfg = PipelineConfig::default();
    let mut p = Pipeline::open(&dir, cfg).unwrap();
    let f = fs::File::open(fixture()).unwrap();
    p.ingest_reader(BufReader::new(f)).unwrap();
    assert_eq!(p.store.count("observations"), 9);
    assert!(p.store.count("incidents") >= 3);
    assert_eq!(p.store.count("quarantine"), 4);
    drop(p);

    let before = store
        .db
        .query("SELECT urgency, confidence, event_type, headline FROM observations WHERE id=2", &[])
        .unwrap();
    store.mark_expected(2, "2026-12-24T16:00:00Z", "known lab tower").unwrap();
    store.mark_expected(2, "2026-12-24T16:05:00Z", "still expected").unwrap();
    let after = store
        .db
        .query("SELECT urgency, confidence, event_type, headline FROM observations WHERE id=2", &[])
        .unwrap();
    assert_eq!(before, after, "marking expected must not rewrite the original classification");
    assert_eq!(store.count("baseline_history"), 2);
    let hist = store
        .db
        .query("SELECT original_urgency, original_confidence, original_headline, note FROM baseline_history ORDER BY id", &[])
        .unwrap();
    assert_eq!(hist[0][0].as_str(), Some("orange"));
    assert_eq!(hist[0][1].as_str(), Some("low"));
    assert_eq!(hist[0][2].as_str(), Some("Unusual cellular identity request"));
    assert_eq!(hist[1][3].as_str(), Some("still expected"));
}

fn snapshot_index(store: &Store) -> String {
    let mut out = String::new();
    for sql in [
        "SELECT id, session_id, sensor_id, monotonic_ms, urgency, confidence, headline, raw_json FROM observations ORDER BY id",
        "SELECT id, session_id, urgency, confidence, headline, observation_count FROM incidents ORDER BY id",
        "SELECT incident_id, observation_id FROM incident_members ORDER BY incident_id, observation_id",
        "SELECT id, observation_id, at_wall, note FROM baseline_history ORDER BY id",
        "SELECT id, line_number, reason FROM quarantine ORDER BY id",
    ] {
        let rows = store.db.query(sql, &[]).unwrap();
        out.push_str(&format!("{:?}\n", rows));
    }
    out
}

#[test]
fn capture_rotation_never_touches_incident_index() {
    let dir = tmpdir("rotate");
    let mut p = Pipeline::open(&dir, PipelineConfig { capture_segment_bytes: 1500, capture_limit_bytes: 1024 * 1024, ..PipelineConfig::default() }).unwrap();
    p.ingest_reader(BufReader::new(fs::File::open(fixture()).unwrap())).unwrap();
    p.store.mark_expected(2, "2026-12-24T16:00:00Z", "baseline").unwrap();
    let before = snapshot_index(&p.store);
    let obs_before = p.store.count("observations");
    let inc_before = p.store.count("incidents");
    assert!(obs_before > 0 && inc_before > 0);

    // Add extra raw capture files, including qmdl/pcap names, plus decoys that must survive.
    let cap = dir.join("captures");
    for i in 0..6 {
        fs::write(cap.join(format!("extra-{}.qmdl", i)), vec![b'q'; 2000]).unwrap();
        fs::write(cap.join(format!("extra-{}.pcap", i)), vec![b'p'; 2000]).unwrap();
    }
    fs::write(cap.join("notes.txt"), b"do not delete").unwrap();
    fs::write(dir.join("index").join("keep.ndjson"), b"index dir decoy").unwrap();
    let index_bytes_before = p.store.index_bytes();

    let report = rotate_captures(&cap, 3000, None).unwrap();
    assert!(!report.deleted.is_empty(), "rotation should delete oldest captures");
    assert!(report.after_bytes <= 3000 || report.after_bytes < report.before_bytes);
    assert!(cap.join("notes.txt").exists(), "non-capture files are not rotated");
    assert!(dir.join("index").join("krestel.sqlite").exists());
    assert!(dir.join("index").join("keep.ndjson").exists(), "rotation must not leave the captures directory");

    let after = snapshot_index(&p.store);
    assert_eq!(before, after, "incident index changed during capture rotation");
    assert_eq!(p.store.count("observations"), obs_before);
    assert_eq!(p.store.count("incidents"), inc_before);
    assert_eq!(p.store.count("baseline_history"), 1);
    assert!(p.store.index_bytes() > 0);
    let _ = index_bytes_before;

    assert!(is_capture_name("raw-000001.ndjson"));
    assert!(is_capture_name("cell.qmdl"));
    assert!(is_capture_name("wifi.pcap"));
    assert!(!is_capture_name("krestel.sqlite"));
    assert!(!is_capture_name("krestel.sqlite-wal"));
    assert!(!is_capture_name("../index/krestel.sqlite"));
}

#[test]
fn alert_patterns_profiles_stealth_quiet_cooldown_ack() {
    let orange = base_pattern(Urgency::Orange, Profile::Balanced);
    let ms: Vec<(StepKind, u32)> = orange.haptic.iter().map(|s| (s.kind, s.ms)).collect();
    assert_eq!(ms, vec![(StepKind::On, 120), (StepKind::Off, 90), (StepKind::On, 120)]);
    assert_eq!(orange.led, "amber_strobe");

    let red = base_pattern(Urgency::Red, Profile::Balanced);
    let ms: Vec<(StepKind, u32)> = red.haptic.iter().map(|s| (s.kind, s.ms)).collect();
    assert_eq!(ms, vec![(StepKind::On, 220), (StepKind::Off, 80), (StepKind::On, 220), (StepKind::Off, 80), (StepKind::On, 300)]);
    assert_eq!(red.led, "red_pulse");

    assert!(base_pattern(Urgency::Green, Profile::Balanced).haptic.is_empty());
    assert_eq!(base_pattern(Urgency::Green, Profile::Balanced).led, "steady_dim_green");
    assert!(base_pattern(Urgency::Yellow, Profile::Balanced).haptic.is_empty());
    assert_eq!(base_pattern(Urgency::Yellow, Profile::AggressiveField).haptic[0].ms, 60);
    assert!(base_pattern(Urgency::Yellow, Profile::QuietTravel).haptic.is_empty());

    let input = |key: &str, t: u64, u: Urgency, minute: u16| AlertInput {
        key: key.into(),
        incident_id: Some(1),
        observation_id: Some(1),
        host_ms: t,
        local_minute: minute,
        urgency: u,
        confidence: Confidence::Low,
        headline: "Odd cell tower ID request".into(),
    };

    // Cooldown / dedup
    let mut eng = AlertEngine::new(AlertConfig { cooldown_ms: 30_000, ..AlertConfig::default() });
    let a = eng.evaluate(input("k", 1000, Urgency::Orange, 600));
    assert!(a.delivered);
    assert_eq!(a.haptic.len(), 3);
    let b = eng.evaluate(input("k", 2000, Urgency::Orange, 600));
    assert!(!b.delivered);
    assert_eq!(b.suppressed_reason.as_deref(), Some("cooldown"));
    assert!(b.haptic.is_empty());
    // escalation breaks cooldown
    let c = eng.evaluate(input("k", 3000, Urgency::Red, 600));
    assert!(c.delivered);
    assert_eq!(c.haptic.len(), 5);
    // after cooldown expires, same level fires again
    let d = eng.evaluate(input("k", 40_000, Urgency::Red, 600));
    assert!(d.delivered);

    // acknowledge silences current banner without removing history
    let mut eng = AlertEngine::new(AlertConfig::default());
    let a = eng.evaluate(input("ack", 0, Urgency::Red, 600));
    assert!(a.delivered);
    eng.acknowledge("ack");
    assert!(eng.banner_silenced);
    let b = eng.evaluate(input("ack", 60_000, Urgency::Red, 600));
    assert!(!b.delivered);
    assert_eq!(b.suppressed_reason.as_deref(), Some("acknowledged"));
    assert_eq!(eng.history.len(), 2, "ack never drops the alert log");
    assert!(eng.history[0].acknowledged);

    // stealth: dark screen and LED off, haptic kept
    let mut eng = AlertEngine::new(AlertConfig { stealth: true, ..AlertConfig::default() });
    let a = eng.evaluate(input("s", 0, Urgency::Orange, 600));
    assert_eq!(a.led, "off");
    assert_eq!(a.lcd, "dark");
    assert_eq!(a.haptic.len(), 3);

    // quiet hours silence vibration
    let mut eng = AlertEngine::new(AlertConfig { quiet_hours: Some((22 * 60, 7 * 60)), ..AlertConfig::default() });
    let night = eng.evaluate(input("q", 0, Urgency::Red, 23 * 60));
    assert!(night.haptic.is_empty());
    assert!(night.delivered);
    let day = eng.evaluate(input("q2", 0, Urgency::Red, 12 * 60));
    assert_eq!(day.haptic.len(), 5);

    // phone payload is opt-in and local only
    let mut eng = AlertEngine::new(AlertConfig::default());
    let a = eng.evaluate(input("p", 0, Urgency::Red, 600));
    assert!(a.phone_payload.is_none());
    let mut eng = AlertEngine::new(AlertConfig { phone_notifications: true, ..AlertConfig::default() });
    let a = eng.evaluate(input("p", 0, Urgency::Red, 600));
    let payload = a.phone_payload.expect("opt-in payload");
    assert_eq!(payload.get("transport").and_then(|v| v.as_str()), Some("local_only"));
    assert_eq!(payload.get("title").and_then(|v| v.as_str()), Some("Odd cell tower ID request"));
}

fn http_exchange(addr: &str, req: &str) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).unwrap();
    buf
}

#[test]
fn http_read_only_csp_and_export_headers() {
    let dir = tmpdir("http");
    let mut p = Pipeline::open(&dir, PipelineConfig::default()).unwrap();
    p.ingest_reader(BufReader::new(fs::File::open(fixture()).unwrap())).unwrap();
    drop(p);

    let store = Store::open(&dir).unwrap();
    let r = route(&store.db, &dir, "GET", "/api/v1/session");
    assert_eq!(r.status, 200);
    let bytes = String::from_utf8(r.to_bytes()).unwrap();
    assert!(bytes.contains(&format!("Content-Security-Policy: {}", CSP)));
    assert!(bytes.contains("X-Content-Type-Options: nosniff"));
    let body = bytes.split("\r\n\r\n").nth(1).unwrap();
    let v = Json::parse(body).unwrap();
    assert_eq!(v.get("is_example_data").and_then(|x| x.as_bool()), Some(false));
    assert!(v.get("events").and_then(|x| x.as_array()).unwrap().len() == 9);
    assert!(!body.contains("<img"), "hostile SSID must be JSON-escaped");

    for path in ["/api/v1/health", "/api/v1/alerts"] {
        let r = route(&store.db, &dir, "GET", path);
        assert_eq!(r.status, 200, "{}", path);
        Json::parse(&r.body).unwrap();
    }
    let r = route(&store.db, &dir, "GET", "/api/v1/export/inc-1");
    assert_eq!(r.status, 200);
    assert!(r.extra_headers.iter().any(|(k, v)| k == "Content-Disposition" && v.starts_with("attachment;")));
    let r = route(&store.db, &dir, "GET", "/api/v1/export/obs-2");
    assert_eq!(r.status, 200);
    let r = route(&store.db, &dir, "GET", "/api/v1/export/../../etc/passwd");
    assert_eq!(r.status, 404);

    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let r = route(&store.db, &dir, method, "/api/v1/session");
        assert_eq!(r.status, 405, "{}", method);
    }
    drop(store);

    // Live socket smoke test
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let bin = env!("CARGO_BIN_EXE_kresteld");
    let mut child = Command::new(bin)
        .args(["serve", "--data-dir", dir.to_str().unwrap(), "--bind", &addr.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut resp = String::new();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(mut s) = TcpStream::connect(addr) {
            let _ = s.write_all(b"GET /api/v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
            let _ = s.read_to_string(&mut resp);
            if !resp.is_empty() {
                break;
            }
        }
    }
    let post = http_exchange(&addr.to_string(), "POST /api/v1/session HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n");
    let export = http_exchange(&addr.to_string(), "GET /api/v1/export/inc-1 HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let _ = child.kill();
    let _ = child.wait();
    assert!(resp.starts_with("HTTP/1.1 200"), "{}", resp);
    assert!(resp.contains(CSP));
    assert!(post.starts_with("HTTP/1.1 405"), "{}", post);
    assert!(export.contains("Content-Disposition: attachment;"));
    assert!(export.contains("X-Content-Type-Options: nosniff"));
    assert!(export.contains(CSP));
}

#[test]
fn incomplete_receive_only_manifest_is_persisted_as_degraded() {
    let dir = tmpdir("incomplete-lock");
    let mut pipeline = Pipeline::open(&dir, PipelineConfig::default()).unwrap();
    pipeline.begin_live().unwrap();
    pipeline.ingest_live_line(
        r#"{"schema_version":"1.0","sensor_id":"esp32-s3","session_id":"lock-test","monotonic_ms":1000,"wall_time":null,"event_kind":"heartbeat","radio_context":{"radio":"system"},"measurements":{"rx_lock":true},"classification":{"event_type":"rx_lock_manifest","urgency":"orange","observed_vs_inferred":"observed","reasons":["partial manifest"]},"confidence":"low"}"#,
    ).unwrap();
    pipeline.finish_live().unwrap();
    drop(pipeline);

    let store = Store::open(&dir).unwrap();
    let row = store.db.query(
        "SELECT lock_state FROM sensors WHERE sensor_id='esp32-s3'",
        &[],
    ).unwrap();
    assert_eq!(row[0][0].as_str(), Some("incomplete"));

    let dashboard = dashboard_session(&store.db, &dir);
    let sensors = dashboard.get("sensors").and_then(|v| v.as_array()).unwrap();
    let sensor = sensors.iter().find(|v| v.get("sensor_id").and_then(|x| x.as_str()) == Some("esp32-s3")).unwrap();
    assert_eq!(sensor.get("state").and_then(|v| v.as_str()), Some("degraded"));
}

#[test]
fn dashboard_history_is_bounded_and_older_observations_are_pageable() {
    let dir = tmpdir("dashboard-window");
    let store = Store::open(&dir).unwrap();
    let indexes = store.db.query(
        "SELECT name FROM sqlite_master WHERE type='index' AND name IN ('idx_obs_host_id', 'idx_incident_start_id') ORDER BY name",
        &[],
    ).unwrap();
    assert_eq!(indexes.len(), 2, "bounded history queries need supporting indexes");
    store.db.execute(
        "INSERT INTO sessions(session_id, first_wall, last_wall, events) VALUES (?1, ?2, ?3, ?4)",
        &[
            Value::Text("s".into()),
            Value::Text("2026-12-28T00:00:00Z".into()),
            Value::Text("2026-12-28T00:16:45Z".into()),
            Value::Int(1005),
        ],
    ).unwrap();

    for i in 1..=1005i64 {
        let raw = format!(
            r#"{{"schema_version":"1.0","sensor_id":"esp32-ble0","session_id":"s","monotonic_ms":{},"wall_time":"2026-12-28T00:00:00Z","event_kind":"observation","radio_context":{{"radio":"ble"}},"measurements":{{}},"classification":{{"event_type":"ble_unknown_device","urgency":"yellow","observed_vs_inferred":"observed","reasons":[]}},"confidence":"low"}}"#,
            i
        );
        store.db.execute(
            "INSERT INTO observations(session_id, sensor_id, monotonic_ms, host_ms, wall_time, event_kind, radio, event_type, urgency, confidence, observed_vs_inferred, headline, family, alertable, reasons_json, notes_json, raw_json, ingest_seq) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            &[
                Value::Text("s".into()),
                Value::Text("esp32-ble0".into()),
                Value::Int(i),
                Value::Int(i),
                Value::Text("2026-12-28T00:00:00Z".into()),
                Value::Text("observation".into()),
                Value::Text("ble".into()),
                Value::Text("ble_unknown_device".into()),
                Value::Text("yellow".into()),
                Value::Text("low".into()),
                Value::Text("observed".into()),
                Value::Text("Unfamiliar Bluetooth device".into()),
                Value::Text("ble_unknown".into()),
                Value::Int(1),
                Value::Text("[]".into()),
                Value::Text("[]".into()),
                Value::Text(raw),
                Value::Int(i),
            ],
        ).unwrap();
    }

    let payload = dashboard_session(&store.db, &dir);
    assert_eq!(payload.get("events").and_then(|v| v.as_array()).unwrap().len(), 1000);
    let window = payload.get("history_window").unwrap();
    assert_eq!(window.get("total_observations").and_then(|v| v.as_i64()), Some(1005));
    assert_eq!(window.get("loaded_observations").and_then(|v| v.as_i64()), Some(1000));
    assert_eq!(window.get("truncated").and_then(|v| v.as_bool()), Some(true));

    let page = route(&store.db, &dir, "GET", "/api/v1/observations?before=6&limit=3");
    assert_eq!(page.status, 200);
    let body = Json::parse(&page.body).unwrap();
    let ids: Vec<i64> = body.get("observations").and_then(|v| v.as_array()).unwrap()
        .iter().map(|v| v.get("id").and_then(|id| id.as_i64()).unwrap()).collect();
    assert_eq!(ids, vec![3, 4, 5]);
    assert_eq!(body.get("has_more").and_then(|v| v.as_bool()), Some(true));

    let last_page = route(&store.db, &dir, "GET", "/api/v1/observations?before=3&limit=3");
    let body = Json::parse(&last_page.body).unwrap();
    let ids: Vec<i64> = body.get("observations").and_then(|v| v.as_array()).unwrap()
        .iter().map(|v| v.get("id").and_then(|id| id.as_i64()).unwrap()).collect();
    assert_eq!(ids, vec![1, 2]);
    assert_eq!(body.get("has_more").and_then(|v| v.as_bool()), Some(false));
}

#[test]
fn http_server_bounds_concurrent_connections() {
    let dir = tmpdir("http-cap");
    let _store = Store::open(&dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let bin = env!("CARGO_BIN_EXE_kresteld");
    let mut child = Command::new(bin)
        .args(["serve", "--data-dir", dir.to_str().unwrap(), "--bind", &addr.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut ready = false;
    for _ in 0..50 {
        if TcpStream::connect(addr).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(ready, "HTTP server did not start listening");

    let mut streams = Vec::new();
    for _ in 0..8 {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(b"GET /api/v1/events/stream?max_secs=60 HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut hello = Vec::new();
        let mut chunk = [0u8; 256];
        while !String::from_utf8_lossy(&hello).contains("event: hello") {
            let n = s.read(&mut chunk).unwrap();
            if n == 0 { break; }
            hello.extend_from_slice(&chunk[..n]);
        }
        assert!(String::from_utf8_lossy(&hello).contains("event: hello"));
        streams.push(s);
    }
    for _ in 0..8 {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(b"GET /api/v1/events/stream?max_secs=60 HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        streams.push(s);
    }

    let overloaded = http_exchange(&addr.to_string(), "GET /api/v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let _ = child.kill();
    let _ = child.wait();
    assert!(overloaded.starts_with("HTTP/1.1 503"), "{}", overloaded);
}

#[test]
fn replay_via_stdin_matches_file() {
    let dir = tmpdir("stdin");
    let bin = env!("CARGO_BIN_EXE_kresteld");
    let input = fs::read(fixture()).unwrap();
    let mut child = Command::new(bin)
        .args(["stdin", "--data-dir", dir.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(&input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("parse_errors: 4"));
    assert!(text.contains("observations_stored: 9"));
    assert!(text.contains("sqlite_journal_mode: wal"));
}

#[allow(dead_code)]
fn _p(_: &Path) {}
