//! Read-only HTTP API stub for the local dashboard.
//!
//! GET endpoints only:
//!   GET /api/v1/session
//!   GET /api/v1/health
//!   GET /api/v1/alerts
//!   GET /api/v1/export/<id>
//!
//! Any other method gets 405. There are no mutation endpoints in read-only mode.
//! Every response carries the restrictive Content-Security-Policy.

use crate::json::Json;
use crate::sqlite::{Db, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none';";

pub struct Response {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: String,
    pub extra_headers: Vec<(String, String)>,
}

impl Response {
    fn json(status: u16, reason: &'static str, body: Json) -> Response {
        Response {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            body: body.dump(),
            extra_headers: vec![],
        }
    }
    fn error(status: u16, reason: &'static str, msg: &str) -> Response {
        Response::json(status, reason, Json::obj(vec![("error", Json::str(msg))]))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut h = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n",
            self.status,
            self.reason,
            self.content_type,
            self.body.len(),
            CSP
        );
        for (k, v) in &self.extra_headers {
            h.push_str(&format!("{}: {}\r\n", k, v));
        }
        h.push_str("\r\n");
        let mut out = h.into_bytes();
        out.extend_from_slice(self.body.as_bytes());
        out
    }
}

fn text_val(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Int(i) => Json::int(*i),
        Value::Real(r) => Json::float(*r),
        Value::Text(t) => Json::str(t.clone()),
    }
}

fn rows_to_json(rows: Vec<Vec<Value>>, cols: &[&str]) -> Json {
    Json::Arr(
        rows.into_iter()
            .map(|r| Json::Obj(cols.iter().zip(r.iter()).map(|(c, v)| (c.to_string(), text_val(v))).collect()))
            .collect(),
    )
}

pub fn session_payload(db: &Db) -> Json {
    let sessions = db
        .query("SELECT session_id, first_wall, last_wall, events FROM sessions ORDER BY session_id", &[])
        .unwrap_or_default();
    let events_rows = db
        .query("SELECT raw_json FROM observations ORDER BY host_ms, id", &[])
        .unwrap_or_default();
    let mut events = Vec::new();
    for r in events_rows {
        if let Some(s) = r.first().and_then(|v| v.as_str()) {
            if let Ok(v) = Json::parse(s) {
                events.push(v);
            }
        }
    }
    let inc_rows = db
        .query(
            "SELECT id, session_id, start_host_ms, end_host_ms, urgency, confidence, event_type, headline, radios_json, reasons_json, observation_count FROM incidents ORDER BY start_host_ms, id",
            &[],
        )
        .unwrap_or_default();
    let mut incidents = Vec::new();
    for r in inc_rows {
        let id = r[0].as_i64().unwrap_or(0);
        let members = db
            .query("SELECT observation_id FROM incident_members WHERE incident_id=?1 ORDER BY observation_id", &[Value::Int(id)])
            .unwrap_or_default();
        // observation_indexes are zero-based positions in the events array ordered by host_ms, id.
        let mut indexes = Vec::new();
        for m in members {
            if let Some(oid) = m.first().and_then(|v| v.as_i64()) {
                let pos = db
                    .query_i64(
                        "SELECT COUNT(*) FROM observations o WHERE (o.host_ms < (SELECT host_ms FROM observations WHERE id=?1)) OR (o.host_ms = (SELECT host_ms FROM observations WHERE id=?1) AND o.id < ?1)",
                        &[Value::Int(oid)],
                    )
                    .unwrap_or(0);
                indexes.push(Json::int(pos));
            }
        }
        let radios = r[8].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Arr(vec![]));
        let reasons = r[9].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Arr(vec![]));
        let radio = match &radios {
            Json::Arr(a) if a.len() == 1 => a[0].clone(),
            Json::Arr(a) if a.len() > 1 => Json::str("multi"),
            _ => Json::str("system"),
        };
        incidents.push(Json::obj(vec![
            ("id", Json::str(format!("inc-{}", id))),
            ("session_id", text_val(&r[1])),
            ("start_host_ms", text_val(&r[2])),
            ("end_host_ms", text_val(&r[3])),
            ("radio", radio),
            ("radios", radios),
            ("urgency", text_val(&r[4])),
            ("confidence", text_val(&r[5])),
            ("event_type", text_val(&r[6])),
            ("headline", text_val(&r[7])),
            ("observed_vs_inferred", Json::str("inferred")),
            ("observation_indexes", Json::Arr(indexes)),
            ("reasons", reasons),
            ("observation_count", text_val(&r[10])),
        ]));
    }
    let baseline = db
        .query(
            "SELECT at_wall, target, action, original_urgency, original_confidence, original_event_type, original_headline, note FROM baseline_history ORDER BY id",
            &[],
        )
        .unwrap_or_default();
    let first = sessions.first();
    Json::obj(vec![
        ("is_example_data", Json::Bool(false)),
        ("schema_version", Json::str("1.0")),
        (
            "session",
            Json::obj(vec![
                ("session_id", first.and_then(|r| r.first()).map(text_val).unwrap_or(Json::Null)),
                ("started_wall", first.and_then(|r| r.get(1)).map(text_val).unwrap_or(Json::Null)),
            ]),
        ),
        ("sessions", rows_to_json(sessions, &["session_id", "first_wall", "last_wall", "events"])),
        ("events", Json::Arr(events)),
        ("incidents", Json::Arr(incidents)),
        (
            "baseline_history",
            rows_to_json(
                baseline,
                &["at_wall", "target", "action", "original_urgency", "original_confidence", "original_event_type", "original_headline", "note"],
            ),
        ),
    ])
}

pub fn health_payload(db: &Db, data_dir: &Path) -> Json {
    let sensors = db
        .query("SELECT sensor_id, radio, last_seen_host_ms, last_heartbeat_host_ms, events, lock_state, note FROM sensors ORDER BY sensor_id", &[])
        .unwrap_or_default();
    let parse_errors = db
        .query("SELECT value FROM meta WHERE key='parse_errors'", &[])
        .ok()
        .and_then(|r| r.first().and_then(|row| row.first()).and_then(|v| v.as_str().map(|s| s.to_string())))
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let index_dir = data_dir.join("index");
    let mut index_bytes = 0u64;
    for name in ["krestel.sqlite", "krestel.sqlite-wal", "krestel.sqlite-shm"] {
        if let Ok(m) = std::fs::metadata(index_dir.join(name)) {
            index_bytes += m.len();
        }
    }
    let mut capture_bytes = 0u64;
    let mut capture_files = 0u64;
    if let Ok(rd) = std::fs::read_dir(data_dir.join("captures")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if crate::storage::is_capture_name(&n) {
                if let Ok(m) = e.metadata() {
                    capture_bytes += m.len();
                    capture_files += 1;
                }
            }
        }
    }
    Json::obj(vec![
        ("status", Json::str("ok")),
        ("receive_only", Json::Bool(true)),
        ("read_only_api", Json::Bool(true)),
        ("sqlite_version", Json::str(crate::sqlite::libversion())),
        ("parse_errors", Json::int(parse_errors)),
        ("observations", Json::int(db.query_i64("SELECT COUNT(*) FROM observations", &[]).unwrap_or(0))),
        ("incidents", Json::int(db.query_i64("SELECT COUNT(*) FROM incidents", &[]).unwrap_or(0))),
        ("quarantine", Json::int(db.query_i64("SELECT COUNT(*) FROM quarantine", &[]).unwrap_or(0))),
        ("sensors", rows_to_json(sensors, &["sensor_id", "radio", "last_seen_host_ms", "last_heartbeat_host_ms", "events", "lock_state", "note"])),
        (
            "storage",
            Json::obj(vec![
                ("incident_index_used_bytes", Json::uint(index_bytes)),
                ("capture_ring_used_bytes", Json::uint(capture_bytes)),
                ("capture_files", Json::uint(capture_files)),
            ]),
        ),
    ])
}

pub fn alerts_payload(db: &Db) -> Json {
    let rows = db
        .query("SELECT id, observation_id, host_ms, urgency, confidence, headline, profile, delivered, suppressed_reason, action_json FROM alerts ORDER BY id", &[])
        .unwrap_or_default();
    let mut out = Vec::new();
    for r in rows {
        let action = r[9].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null);
        out.push(Json::obj(vec![
            ("id", text_val(&r[0])),
            ("observation_id", text_val(&r[1])),
            ("host_ms", text_val(&r[2])),
            ("urgency", text_val(&r[3])),
            ("confidence", text_val(&r[4])),
            ("headline", text_val(&r[5])),
            ("profile", text_val(&r[6])),
            ("delivered", Json::Bool(r[7].as_i64() == Some(1))),
            ("suppressed_reason", text_val(&r[8])),
            ("action", action),
        ]));
    }
    Json::obj(vec![("alerts", Json::Arr(out))])
}

fn safe_export_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn export_payload(db: &Db, id: &str) -> Option<(String, Json)> {
    if !safe_export_id(id) {
        return None;
    }
    if let Some(num) = id.strip_prefix("obs-").and_then(|s| s.parse::<i64>().ok()) {
        let rows = db.query("SELECT raw_json, headline, urgency, confidence FROM observations WHERE id=?1", &[Value::Int(num)]).ok()?;
        let r = rows.first()?;
        let raw = r[0].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null);
        return Some((
            format!("krestel-observation-{}.json", num),
            Json::obj(vec![
                ("kind", Json::str("observation")),
                ("id", Json::int(num)),
                ("headline", text_val(&r[1])),
                ("urgency", text_val(&r[2])),
                ("confidence", text_val(&r[3])),
                ("event", raw),
            ]),
        ));
    }
    let num = id.strip_prefix("inc-").unwrap_or(id).parse::<i64>().ok()?;
    let rows = db
        .query(
            "SELECT session_id, start_host_ms, end_host_ms, urgency, confidence, event_type, headline, radios_json, reasons_json FROM incidents WHERE id=?1",
            &[Value::Int(num)],
        )
        .ok()?;
    let r = rows.first()?;
    let members = db
        .query(
            "SELECT o.id, o.raw_json FROM observations o JOIN incident_members m ON m.observation_id=o.id WHERE m.incident_id=?1 ORDER BY o.host_ms, o.id",
            &[Value::Int(num)],
        )
        .unwrap_or_default();
    let obs = members
        .into_iter()
        .map(|m| {
            Json::obj(vec![
                ("id", text_val(&m[0])),
                ("event", m[1].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null)),
            ])
        })
        .collect();
    Some((
        format!("krestel-incident-{}.json", num),
        Json::obj(vec![
            ("kind", Json::str("incident")),
            ("id", Json::str(format!("inc-{}", num))),
            ("session_id", text_val(&r[0])),
            ("start_host_ms", text_val(&r[1])),
            ("end_host_ms", text_val(&r[2])),
            ("urgency", text_val(&r[3])),
            ("confidence", text_val(&r[4])),
            ("event_type", text_val(&r[5])),
            ("headline", text_val(&r[6])),
            ("radios", r[7].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Arr(vec![]))),
            ("reasons", r[8].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Arr(vec![]))),
            ("observations", Json::Arr(obs)),
        ]),
    ))
}

/// Route one request. Pure function of method + path, so it is easy to test.
pub fn route(db: &Db, data_dir: &Path, method: &str, path: &str) -> Response {
    let path = path.split('?').next().unwrap_or(path);
    if method != "GET" && method != "HEAD" {
        let mut r = Response::error(405, "Method Not Allowed", "read-only API: only GET is supported");
        r.extra_headers.push(("Allow".into(), "GET, HEAD".into()));
        return r;
    }
    let mut resp = match path {
        "/api/v1/session" => Response::json(200, "OK", session_payload(db)),
        "/api/v1/health" => Response::json(200, "OK", health_payload(db, data_dir)),
        "/api/v1/alerts" => Response::json(200, "OK", alerts_payload(db)),
        p if p.starts_with("/api/v1/export/") => {
            let id = &p["/api/v1/export/".len()..];
            match export_payload(db, id) {
                Some((filename, body)) => {
                    let mut r = Response::json(200, "OK", body);
                    r.extra_headers.push(("Content-Disposition".into(), format!("attachment; filename=\"{}\"", filename)));
                    r
                }
                None => Response::error(404, "Not Found", "no such export"),
            }
        }
        "/" => {
            let mut r = Response::json(
                200,
                "OK",
                Json::obj(vec![
                    ("service", Json::str("kresteld")),
                    ("read_only", Json::Bool(true)),
                    (
                        "endpoints",
                        Json::Arr(vec![
                            Json::str("/api/v1/session"),
                            Json::str("/api/v1/health"),
                            Json::str("/api/v1/alerts"),
                            Json::str("/api/v1/export/<id>"),
                        ]),
                    ),
                ]),
            );
            r.content_type = "application/json; charset=utf-8";
            r
        }
        _ => Response::error(404, "Not Found", "not found"),
    };
    if method == "HEAD" {
        resp.body.clear();
    }
    resp
}

fn handle(db: &Db, data_dir: &Path, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let resp = if buf.len() > 16 * 1024 {
        Response::error(431, "Request Header Fields Too Large", "request too large")
    } else {
        route(db, data_dir, &method, &path)
    };
    let _ = stream.write_all(&resp.to_bytes());
    let _ = stream.flush();
}

/// Serve forever on the given address (default should be loopback).
pub fn serve(data_dir: &Path, bind: &str) -> std::io::Result<()> {
    let db = Db::open(&data_dir.join("index").join("krestel.sqlite")).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    db.exec("PRAGMA foreign_keys=ON;").ok();
    let listener = TcpListener::bind(bind)?;
    eprintln!("kresteld read-only API listening on http://{}", bind);
    for conn in listener.incoming() {
        match conn {
            Ok(s) => handle(&db, data_dir, s),
            Err(_) => continue,
        }
    }
    Ok(())
}
