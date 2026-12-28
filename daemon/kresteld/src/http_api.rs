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

// Bound the number of request handlers and the initial dashboard payload. SSE
// streams occupy a worker while connected, so an unbounded thread-per-client
// server would let local clients exhaust the hotspot's small memory budget.
const MAX_HTTP_WORKERS: usize = 8;
const HTTP_QUEUE_CAPACITY: usize = 8;
const DASHBOARD_EVENT_LIMIT: i64 = 1000;
const DASHBOARD_INCIDENT_LIMIT: i64 = 500;
const DASHBOARD_ALERT_LIMIT: i64 = 250;
const DASHBOARD_BASELINE_LIMIT: i64 = 250;

pub struct Response {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: String,
    pub extra_headers: Vec<(String, String)>,
    /// Binary/static body (served instead of body when present).
    pub raw_body: Option<Vec<u8>>,
}

impl Response {
    fn json(status: u16, reason: &'static str, body: Json) -> Response {
        Response {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            body: body.dump(),
            extra_headers: vec![],
            raw_body: None,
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
            self.raw_body.as_ref().map(|b| b.len()).unwrap_or(self.body.len()),
            CSP
        );
        for (k, v) in &self.extra_headers {
            h.push_str(&format!("{}: {}\r\n", k, v));
        }
        h.push_str("\r\n");
        let mut out = h.into_bytes();
        match &self.raw_body {
            Some(b) => out.extend_from_slice(b),
            None => out.extend_from_slice(self.body.as_bytes()),
        }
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
    let mut event_rows = db
        .query(
            "SELECT id, raw_json FROM observations ORDER BY host_ms DESC, id DESC LIMIT ?1",
            &[Value::Int(DASHBOARD_EVENT_LIMIT)],
        )
        .unwrap_or_default();
    event_rows.reverse();
    let mut event_ids = Vec::new();
    let mut events = Vec::new();
    for row in event_rows {
        if let (Some(id), Some(raw)) = (
            row.first().and_then(|v| v.as_i64()),
            row.get(1).and_then(|v| v.as_str()),
        ) {
            if let Ok(event) = Json::parse(raw) {
                event_ids.push(id);
                events.push(event);
            }
        }
    }
    let incidents = incidents_json_for(db, Some(&event_ids));
    let mut baseline = db
        .query(
            "SELECT at_wall, target, action, original_urgency, original_confidence, original_event_type, original_headline, note FROM baseline_history ORDER BY id DESC LIMIT ?1",
            &[Value::Int(DASHBOARD_BASELINE_LIMIT)],
        )
        .unwrap_or_default();
    baseline.reverse();
    let total_observations = db
        .query_i64("SELECT COUNT(*) FROM observations", &[])
        .unwrap_or(0);
    let loaded_observations = events.len() as i64;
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
            "history_window",
            Json::obj(vec![
                ("total_observations", Json::int(total_observations)),
                ("loaded_observations", Json::int(loaded_observations)),
                ("truncated", Json::Bool(total_observations > loaded_observations)),
            ]),
        ),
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
    let mut rows = db
        .query(
            "SELECT id, observation_id, host_ms, urgency, confidence, headline, profile, delivered, suppressed_reason, action_json FROM alerts ORDER BY id DESC LIMIT ?1",
            &[Value::Int(DASHBOARD_ALERT_LIMIT)],
        )
        .unwrap_or_default();
    rows.reverse();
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
    route_with(db, data_dir, method, path, &ServeOptions::default())
}

pub fn route_with(db: &Db, data_dir: &Path, method: &str, path: &str, opts: &ServeOptions) -> Response {
    let query_path = path;
    let path = path.split('?').next().unwrap_or(path);
    if method != "GET" && method != "HEAD" {
        let mut r = Response::error(405, "Method Not Allowed", "read-only API: only GET is supported");
        r.extra_headers.push(("Allow".into(), "GET, HEAD".into()));
        return r;
    }
    let mut resp = match path {
        "/api/v1/session" => Response::json(200, "OK", dashboard_session(db, data_dir)),
        "/api/v1/health" => {
            let mut h = health_payload(db, data_dir);
            if let Json::Obj(v) = &mut h {
                v.push(("source".into(), Json::str("kresteld")));
                v.push(("input_state".into(), Json::str(meta_value(db, "live_input_state").unwrap_or_else(|| "not_live".into()))));
                v.push(("latest_observation_id".into(), Json::int(db.query_i64("SELECT COALESCE(MAX(id), 0) FROM observations", &[]).unwrap_or(0))));
            }
            Response::json(200, "OK", h)
        }
        "/api/v1/alerts" => Response::json(200, "OK", alerts_payload(db)),
        "/api/v1/incidents" => Response::json(200, "OK", incidents_payload(db)),
        "/api/v1/observations" => {
            let limit = query_param(query_path, "limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(1000).clamp(1, 10000);
            if let Some(before) = query_param(query_path, "before").and_then(|s| s.parse::<i64>().ok()) {
                Response::json(200, "OK", observations_before_payload(db, before, limit))
            } else {
                let since = query_param(query_path, "since").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                Response::json(200, "OK", observations_payload(db, since, limit))
            }
        }
        "/api/v1/coverage" => Response::json(200, "OK", coverage_payload(db)),
        "/api/v1/locks" => Response::json(200, "OK", locks_payload(db)),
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
        p if p.starts_with("/api/") => Response::error(404, "Not Found", "not found"),
        "/api" => Response::error(404, "Not Found", "not found"),
        p if opts.web_dir.is_some() => static_response(opts.web_dir.as_ref().unwrap(), p),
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
                            Json::str("/api/v1/incidents"),
                            Json::str("/api/v1/observations?since=<id>"),
                            Json::str("/api/v1/observations?before=<id>&limit=<n>"),
                            Json::str("/api/v1/coverage"),
                            Json::str("/api/v1/locks"),
                            Json::str("/api/v1/events/stream"),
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
        if let Some(b) = resp.raw_body.as_mut() {
            b.clear();
        }
    }
    resp
}

fn sse_observation_rows(db: &Db, since: i64) -> Vec<(i64, String)> {
    db.query(
        "SELECT id, sensor_id, event_kind, event_type, urgency, confidence, headline, raw_json FROM observations WHERE id > ?1 ORDER BY id LIMIT 500",
        &[Value::Int(since)],
    )
    .unwrap_or_default()
    .into_iter()
    .map(|r| {
        let id = r[0].as_i64().unwrap_or(0);
        let obj = Json::obj(vec![
            ("id", Json::int(id)),
            ("sensor_id", text_val(&r[1])),
            ("event_kind", text_val(&r[2])),
            ("event_type", text_val(&r[3])),
            ("urgency", text_val(&r[4])),
            ("confidence", text_val(&r[5])),
            ("headline", text_val(&r[6])),
            ("event", r[7].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null)),
        ]);
        (id, obj.dump())
    })
    .collect()
}

/// Server-Sent Events stream of new observations. Read-only; ends after max_secs
/// (the browser EventSource reconnects automatically) or when the client leaves.
fn serve_sse(db_path: &Path, mut stream: TcpStream, since: Option<i64>, max_secs: u64) {
    let db = match Db::open(db_path) {
        Ok(d) => d,
        Err(_) => return,
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        CSP
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut cursor = match since {
        Some(s) => s,
        None => db.query_i64("SELECT COALESCE(MAX(id), 0) FROM observations", &[]).unwrap_or(0),
    };
    let hello = format!("retry: 2000\nevent: hello\ndata: {{\"cursor\":{},\"read_only\":true}}\n\n", cursor);
    if stream.write_all(hello.as_bytes()).is_err() {
        return;
    }
    let start = std::time::Instant::now();
    let mut last_beat = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(max_secs) {
        let rows = sse_observation_rows(&db, cursor);
        for (id, data) in rows {
            let msg = format!("id: {}\nevent: observation\ndata: {}\n\n", id, data);
            if stream.write_all(msg.as_bytes()).is_err() {
                return;
            }
            cursor = id;
        }
        if last_beat.elapsed() >= Duration::from_secs(5) {
            last_beat = std::time::Instant::now();
            if stream.write_all(format!(": keepalive cursor={}\n\n", cursor).as_bytes()).is_err() {
                return;
            }
        }
        let _ = stream.flush();
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn handle(db_path: &Path, data_dir: &Path, opts: &ServeOptions, mut stream: TcpStream) {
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
    if buf.len() > 16 * 1024 {
        let resp = Response::error(431, "Request Header Fields Too Large", "request too large");
        let _ = stream.write_all(&resp.to_bytes());
        return;
    }
    let bare = path.split('?').next().unwrap_or("");
    if bare == "/api/v1/events/stream" {
        if method != "GET" {
            let mut r = Response::error(405, "Method Not Allowed", "read-only API: only GET is supported");
            r.extra_headers.push(("Allow".into(), "GET".into()));
            let _ = stream.write_all(&r.to_bytes());
            return;
        }
        let since = query_param(&path, "since").and_then(|s| s.parse::<i64>().ok());
        let max_secs = query_param(&path, "max_secs").and_then(|s| s.parse::<u64>().ok()).unwrap_or(300).clamp(1, 3600);
        serve_sse(db_path, stream, since, max_secs);
        return;
    }
    let db = match Db::open(db_path) {
        Ok(d) => d,
        Err(e) => {
            let r = Response::error(500, "Internal Server Error", &format!("database unavailable: {}", e));
            let _ = stream.write_all(&r.to_bytes());
            return;
        }
    };
    let resp = route_with(&db, data_dir, &method, &path, opts);
    let _ = stream.write_all(&resp.to_bytes());
    let _ = stream.flush();
}

/// Serve forever on the given address (default should be loopback).
pub fn serve(data_dir: &Path, bind: &str) -> std::io::Result<()> {
    serve_with(data_dir, bind, ServeOptions::default())
}

/// Serve forever, optionally serving the static dashboard from opts.web_dir.
/// One thread per connection so a long-lived SSE stream never blocks other requests.
pub fn serve_with(data_dir: &Path, bind: &str, opts: ServeOptions) -> std::io::Result<()> {
    let db_path = data_dir.join("index").join("krestel.sqlite");
    let db = Db::open(&db_path).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    db.exec("PRAGMA foreign_keys=ON;").ok();
    drop(db);
    let listener = TcpListener::bind(bind)?;
    match &opts.web_dir {
        Some(w) => eprintln!("kresteld read-only API + dashboard listening on http://{} (web dir {})", bind, w.display()),
        None => eprintln!("kresteld read-only API listening on http://{}", bind),
    }
    let data_dir = std::sync::Arc::new(data_dir.to_path_buf());
    let opts = std::sync::Arc::new(opts);
    let db_path = std::sync::Arc::new(db_path);
    let (tx, rx) = std::sync::mpsc::sync_channel::<TcpStream>(HTTP_QUEUE_CAPACITY);
    let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));

    // Fixed workers prevent one thread per connection. The bounded queue
    // applies backpressure; excess clients receive 503 instead of consuming
    // unbounded RAM/threads. A worker releases the receiver lock before
    // handling a connection, so multiple workers can serve concurrently.
    for _ in 0..MAX_HTTP_WORKERS {
        let d = data_dir.clone();
        let o = opts.clone();
        let p = db_path.clone();
        let worker_rx = rx.clone();
        std::thread::spawn(move || loop {
            let next = {
                let guard = worker_rx.lock().unwrap_or_else(|e| e.into_inner());
                guard.recv()
            };
            let Ok(stream) = next else { break; };
            handle(&p, &d, &o, stream);
        });
    }

    for conn in listener.incoming() {
        match conn {
            Ok(mut stream) => {
                if let Err(err) = tx.try_send(stream) {
                    stream = match err {
                        std::sync::mpsc::TrySendError::Full(s)
                        | std::sync::mpsc::TrySendError::Disconnected(s) => s,
                    };
                    // Drain the bounded request header before closing. Closing a
                    // TCP socket with unread request bytes can turn a valid 503
                    // into a reset at the client, hiding the overload response.
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    let mut header = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while header.len() < 16 * 1024 {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                header.extend_from_slice(&chunk[..n]);
                                if header.windows(4).any(|w| w == b"\\r\\n\\r\\n") {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let busy = Response::error(503, "Service Unavailable", "server busy; retry shortly");
                    let _ = stream.write_all(&busy.to_bytes());
                }
            }
            Err(_) => continue,
        }
    }
    Ok(())
}

// Dashboard-shaped session, list endpoints, locks, static files, SSE.

fn query_param(path: &str, key: &str) -> Option<String> {
    let q = path.split_once('?')?.1;
    for pair in q.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = h {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn meta_value(db: &Db, key: &str) -> Option<String> {
    db.query("SELECT value FROM meta WHERE key=?1", &[Value::Text(key.to_string())])
        .ok()
        .and_then(|r| r.first().and_then(|row| row.first()).and_then(|v| v.as_str().map(|s| s.to_string())))
}

fn raw_events(db: &Db) -> Vec<(i64, i64, Json)> {
    raw_events_with_ids(db, DASHBOARD_EVENT_LIMIT)
        .into_iter()
        .map(|(_, h, e)| (0, h, e))
        .collect()
}

/// Most recent bounded observation window, returned in chronological order.
fn raw_events_with_ids(db: &Db, limit: i64) -> Vec<(i64, i64, Json)> {
    let mut rows = db
        .query(
            "SELECT id, host_ms, raw_json FROM observations ORDER BY host_ms DESC, id DESC LIMIT ?1",
            &[Value::Int(limit.clamp(1, DASHBOARD_EVENT_LIMIT))],
        )
        .unwrap_or_default();
    rows.reverse();
    rows.into_iter()
        .filter_map(|r| {
            let id = r.first().and_then(|v| v.as_i64())?;
            let host = r.get(1).and_then(|v| v.as_i64()).unwrap_or(0);
            let raw = r.get(2).and_then(|v| v.as_str()).and_then(|s| Json::parse(s).ok())?;
            Some((id, host, raw))
        })
        .collect()
}

fn incidents_json(db: &Db) -> Vec<Json> {
    incidents_json_for(db, None)
}

/// Incidents with observation_indexes. When order is given (observation ids in the
/// exact order of the events array sent to the dashboard), indexes are computed from
/// that snapshot so a live ingest running concurrently can never produce an index
/// past the end of the events array.
fn incidents_json_for(db: &Db, order: Option<&[i64]>) -> Vec<Json> {
    let mut inc_rows = db
        .query(
            "SELECT id, session_id, start_host_ms, end_host_ms, urgency, confidence, event_type, headline, radios_json, reasons_json, observation_count FROM incidents ORDER BY start_host_ms DESC, id DESC LIMIT ?1",
            &[Value::Int(DASHBOARD_INCIDENT_LIMIT)],
        )
        .unwrap_or_default();
    inc_rows.reverse();
    let mut incidents = Vec::new();
    for r in inc_rows {
        let id = r[0].as_i64().unwrap_or(0);
        let members = db
            .query("SELECT observation_id FROM incident_members WHERE incident_id=?1 ORDER BY observation_id", &[Value::Int(id)])
            .unwrap_or_default();
        let mut indexes = Vec::new();
        for m in members {
            if let Some(oid) = m.first().and_then(|v| v.as_i64()) {
                if let Some(ord) = order {
                    if let Some(pos) = ord.iter().position(|x| *x == oid) {
                        indexes.push(Json::int(pos as i64));
                    }
                    continue;
                }
                let pos = db
                    .query_i64(
                        "SELECT COUNT(*) FROM observations o WHERE (o.host_ms < (SELECT host_ms FROM observations WHERE id=?1)) OR (o.host_ms = (SELECT host_ms FROM observations WHERE id=?1) AND o.id < ?1)",
                        &[Value::Int(oid)],
                    )
                    .unwrap_or(0);
                indexes.push(Json::int(pos));
            }
        }
        // When building the dashboard's bounded event window, omit incidents
        // whose observations all predate that window instead of showing empty links.
        if order.is_some() && indexes.is_empty() {
            continue;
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
    incidents
}

pub fn incidents_payload(db: &Db) -> Json {
    Json::obj(vec![("incidents", Json::Arr(incidents_json(db)))])
}

/// Observations with id greater than the cursor, ordered by id (for live polling).
pub fn observations_payload(db: &Db, since: i64, limit: i64) -> Json {
    let rows = db
        .query(
            "SELECT id, ingest_seq, host_ms, sensor_id, event_kind, radio, event_type, urgency, confidence, headline, raw_json FROM observations WHERE id > ?1 ORDER BY id LIMIT ?2",
            &[Value::Int(since), Value::Int(limit)],
        )
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut cursor = since;
    for r in rows {
        let id = r[0].as_i64().unwrap_or(0);
        cursor = cursor.max(id);
        out.push(Json::obj(vec![
            ("id", Json::int(id)),
            ("ingest_seq", text_val(&r[1])),
            ("host_ms", text_val(&r[2])),
            ("sensor_id", text_val(&r[3])),
            ("event_kind", text_val(&r[4])),
            ("radio", text_val(&r[5])),
            ("event_type", text_val(&r[6])),
            ("urgency", text_val(&r[7])),
            ("confidence", text_val(&r[8])),
            ("headline", text_val(&r[9])),
            ("event", r[10].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null)),
        ]));
    }
    let latest = db.query_i64("SELECT COALESCE(MAX(id), 0) FROM observations", &[]).unwrap_or(0);
    Json::obj(vec![
        ("since", Json::int(since)),
        ("cursor", Json::int(cursor)),
        ("latest_id", Json::int(latest)),
        ("observations", Json::Arr(out)),
    ])
}

fn ev_str<'a>(e: &'a Json, path: &[&str]) -> Option<&'a str> {
    let mut cur = e;
    for p in path {
        cur = cur.get(p)?;
    }
    cur.as_str()
}

/// Return an older page of observations for historical review. Rows are
/// fetched newest-first from the cursor, then returned in chronological order.
pub fn observations_before_payload(db: &Db, before: i64, limit: i64) -> Json {
    let limit = limit.clamp(1, 10000);
    let mut rows = db
        .query(
            "SELECT id, ingest_seq, host_ms, sensor_id, event_kind, radio, event_type, urgency, confidence, headline, raw_json FROM observations WHERE id < ?1 ORDER BY id DESC LIMIT ?2",
            &[Value::Int(before), Value::Int(limit)],
        )
        .unwrap_or_default();
    rows.reverse();
    let mut out = Vec::new();
    let mut cursor = before;
    for r in rows {
        let id = r[0].as_i64().unwrap_or(0);
        cursor = cursor.min(id);
        out.push(Json::obj(vec![
            ("id", Json::int(id)),
            ("ingest_seq", text_val(&r[1])),
            ("host_ms", text_val(&r[2])),
            ("sensor_id", text_val(&r[3])),
            ("event_kind", text_val(&r[4])),
            ("radio", text_val(&r[5])),
            ("event_type", text_val(&r[6])),
            ("urgency", text_val(&r[7])),
            ("confidence", text_val(&r[8])),
            ("headline", text_val(&r[9])),
            ("event", r[10].as_str().and_then(|s| Json::parse(s).ok()).unwrap_or(Json::Null)),
        ]));
    }
    let has_more = if out.is_empty() {
        false
    } else {
        db.query_i64("SELECT EXISTS(SELECT 1 FROM observations WHERE id < ?1)", &[Value::Int(cursor)]).unwrap_or(0) == 1
    };
    Json::obj(vec![
        ("before", Json::int(before)),
        ("cursor", Json::int(cursor)),
        ("has_more", Json::Bool(has_more)),
        ("observations", Json::Arr(out)),
    ])
}

/// Coverage summary built only from stored coverage/gap records.
pub fn coverage_payload(db: &Db) -> Json {
    use std::collections::BTreeMap;
    let events = raw_events(db);
    let mut wifi: BTreeMap<i64, (f64, i64, i64)> = BTreeMap::new();
    let mut sub: BTreeMap<String, (f64, f64, i64, i64)> = BTreeMap::new();
    let mut wifi_gaps = 0i64;
    let mut wifi_gap_ms = 0f64;
    let mut sub_gaps = 0i64;
    let mut sub_gap_ms = 0f64;
    let mut records = Vec::new();
    let mut min_host = i64::MAX;
    let mut max_host = 0i64;
    for (_, host, e) in &events {
        min_host = min_host.min(*host);
        max_host = max_host.max(*host);
        let kind = ev_str(e, &["event_kind"]).unwrap_or("");
        let radio = ev_str(e, &["radio_context", "radio"]).unwrap_or("");
        let m = e.get("measurements");
        let observed_ms = m.and_then(|m| m.get("observed_ms")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        if kind == "coverage" && radio == "wifi" {
            let ch = e.get("radio_context").and_then(|c| c.get("channel")).and_then(|v| v.as_i64()).unwrap_or(0);
            let frames = m.and_then(|m| m.get("frames")).and_then(|v| v.as_i64()).unwrap_or(0);
            let ent = wifi.entry(ch).or_insert((0.0, 0, 0));
            ent.0 += observed_ms / 1000.0;
            ent.1 += 1;
            ent.2 += frames;
        } else if kind == "coverage" && radio == "subghz" {
            let f = e.get("radio_context").and_then(|c| c.get("frequency_mhz")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let key = format!("{:.2}", f);
            let bursts = m.and_then(|m| m.get("bursts")).and_then(|v| v.as_i64()).unwrap_or(0);
            let ent = sub.entry(key).or_insert((f, 0.0, 0, 0));
            ent.1 += observed_ms / 1000.0;
            ent.2 += 1;
            ent.3 += bursts;
        } else if kind == "gap" {
            let gap = m.and_then(|m| m.get("gap_ms")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            if radio == "wifi" {
                wifi_gaps += 1;
                wifi_gap_ms += gap;
            } else if radio == "subghz" {
                sub_gaps += 1;
                sub_gap_ms += gap;
            }
        }
        if kind == "coverage" || kind == "gap" {
            records.push(e.clone());
        }
    }
    let duration_s = if min_host == i64::MAX { 0.0 } else { (max_host - min_host) as f64 / 1000.0 };
    let wifi_channels: Vec<Json> = wifi
        .iter()
        .map(|(ch, (s, dwells, frames))| {
            Json::obj(vec![
                ("channel", Json::int(*ch)),
                ("observed_s", Json::float((*s * 10.0).round() / 10.0)),
                ("dwells", Json::int(*dwells)),
                ("frames", Json::int(*frames)),
            ])
        })
        .collect();
    let sub_freqs: Vec<Json> = sub
        .values()
        .map(|(f, s, dwells, bursts)| {
            Json::obj(vec![
                ("frequency_mhz", Json::float(*f)),
                ("observed_s", Json::float((*s * 10.0).round() / 10.0)),
                ("dwells", Json::int(*dwells)),
                ("bursts", Json::int(*bursts)),
                ("occupancy_pct", Json::int(0)),
            ])
        })
        .collect();
    let total_observations = db.query_i64("SELECT COUNT(*) FROM observations", &[]).unwrap_or(0);
    Json::obj(vec![
        ("session_duration_s", Json::float(duration_s.round())),
        ("window_observations", Json::int(events.len() as i64)),
        ("window_limited", Json::Bool(total_observations > events.len() as i64)),
        (
            "wifi",
            Json::obj(vec![
                ("sequential_hopping", Json::Bool(true)),
                ("simultaneous_channels", Json::Bool(false)),
                ("channels", Json::Arr(wifi_channels)),
                ("switch_gaps", Json::int(wifi_gaps)),
                ("switch_gap_ms_avg", Json::float(if wifi_gaps > 0 { (wifi_gap_ms / wifi_gaps as f64).round() } else { 0.0 })),
                ("gap_total_s", Json::float((wifi_gap_ms / 100.0).round() / 10.0)),
            ]),
        ),
        (
            "subghz",
            Json::obj(vec![
                ("sequential_sweep", Json::Bool(true)),
                ("simultaneous_reception", Json::Bool(false)),
                ("sweep_cycles", Json::int(sub.values().map(|v| v.2).min().unwrap_or(0))),
                ("frequencies", Json::Arr(sub_freqs)),
                ("gaps", Json::Arr(vec![])),
                ("gap_records", Json::int(sub_gaps)),
                ("gap_total_s", Json::float((sub_gap_ms / 100.0).round() / 10.0)),
            ]),
        ),
        ("records", Json::Arr(records)),
    ])
}

/// Receive-only lock status as reported by the sensors themselves.
pub fn locks_payload(db: &Db) -> Json {
    // Count historical violations in SQL; only the recent bounded window is
    // needed to report the latest heartbeat counters and lock state.
    let violations = db
        .query_i64("SELECT COUNT(*) FROM observations WHERE event_type='rx_lock_violation'", &[])
        .unwrap_or(0);
    let manifest_seen = db
        .query_i64("SELECT COUNT(*) FROM observations WHERE event_type='rx_lock_manifest'", &[])
        .unwrap_or(0) > 0;
    let events = raw_events(db);
    let mut last_violation_count: Option<i64> = None;
    let mut last_ignored: Option<i64> = None;
    let mut last_lock_state = "unknown".to_string();
    let mut per_sensor: Vec<Json> = Vec::new();
    for (_, _, e) in &events {
        let m = e.get("measurements");
        if let Some(v) = m.and_then(|m| m.get("lock_violation_count")).and_then(|v| v.as_i64()) {
            last_violation_count = Some(v);
        }
        if let Some(v) = m.and_then(|m| m.get("inbound_bytes_ignored")).and_then(|v| v.as_i64()) {
            last_ignored = Some(v);
        }
        if let Some(v) = m.and_then(|m| m.get("rx_lock")).and_then(|v| v.as_bool()) {
            last_lock_state = if v { "locked".into() } else { "unlocked".into() };
        }
    }
    let sensors = db
        .query("SELECT sensor_id, lock_state, events FROM sensors ORDER BY sensor_id", &[])
        .unwrap_or_default();
    for r in sensors {
        per_sensor.push(Json::obj(vec![
            ("sensor_id", text_val(&r[0])),
            ("lock_state", text_val(&r[1])),
            ("events", text_val(&r[2])),
        ]));
    }
    Json::obj(vec![
        ("receive_only", Json::Bool(true)),
        ("daemon_writes_to_sensor", Json::Bool(false)),
        ("rx_lock_manifest_seen", Json::Bool(manifest_seen)),
        ("last_reported_rx_lock", Json::str(last_lock_state)),
        ("rx_lock_violation_events", Json::int(violations)),
        ("sensor_lock_violation_count", last_violation_count.map(Json::int).unwrap_or(Json::Null)),
        ("sensor_inbound_bytes_ignored", last_ignored.map(Json::int).unwrap_or(Json::Null)),
        ("input_mode", Json::str(meta_value(db, "live_input_mode").unwrap_or_else(|| "not_live".into()))),
        ("input_path", meta_value(db, "live_input_path").map(Json::str).unwrap_or(Json::Null)),
        ("input_state", Json::str(meta_value(db, "live_input_state").unwrap_or_else(|| "not_live".into()))),
        ("input_connects", Json::int(meta_value(db, "live_input_connects").and_then(|s| s.parse().ok()).unwrap_or(0))),
        ("input_disconnects", Json::int(meta_value(db, "live_input_disconnects").and_then(|s| s.parse().ok()).unwrap_or(0))),
        ("partial_lines_dropped", Json::int(meta_value(db, "live_partial_lines_dropped").and_then(|s| s.parse().ok()).unwrap_or(0))),
        ("sensors", Json::Arr(per_sensor)),
    ])
}

fn sensor_radio(sensor_id: &str, radio: &str) -> String {
    match sensor_id {
        "esp32-cc1101" => "subghz".into(),
        "esp32-ble0" => "ble".into(),
        "wifi-mon0" => "wifi".into(),
        "cell-diag0" => "cellular".into(),
        _ => radio.to_string(),
    }
}

fn sensor_name(radio: &str) -> &'static str {
    match radio {
        "cellular" => "Cell",
        "wifi" => "Wi-Fi",
        "subghz" => "Sub-GHz",
        "ble" => "Bluetooth",
        _ => "Host",
    }
}

/// Session payload shaped for the web dashboard (web/app.js), built from SQLite.
pub fn dashboard_session(db: &Db, data_dir: &Path) -> Json {
    let events_all = raw_events_with_ids(db, DASHBOARD_EVENT_LIMIT);
    let event_ids: Vec<i64> = events_all.iter().map(|(id, _, _)| *id).collect();
    let events: Vec<Json> = events_all.iter().map(|(_, _, e)| e.clone()).collect();
    let sessions = db
        .query("SELECT session_id, first_wall, last_wall, events FROM sessions ORDER BY rowid", &[])
        .unwrap_or_default();
    let sid = sessions
        .iter()
        .filter_map(|r| r.first().and_then(|v| v.as_str()))
        .find(|s| !s.starts_with("rf-") && *s != "kresteld-link")
        .or_else(|| sessions.first().and_then(|r| r.first()).and_then(|v| v.as_str()))
        .unwrap_or("no-session")
        .to_string();
    let started_wall = sessions
        .iter()
        .find(|r| r.first().and_then(|v| v.as_str()) == Some(sid.as_str()))
        .and_then(|r| r.get(1).and_then(|v| v.as_str()).map(|s| s.to_string()));
    // Full-session duration and total count are cheap indexed aggregates; the
    // dashboard itself only materializes the most recent bounded event window.
    let min_host = db.query_i64("SELECT COALESCE(MIN(host_ms), 0) FROM observations", &[]).unwrap_or(0);
    let max_host = db.query_i64("SELECT COALESCE(MAX(host_ms), 0) FROM observations", &[]).unwrap_or(0);
    let total_observations = db.query_i64("SELECT COUNT(*) FROM observations", &[]).unwrap_or(0);

    let sensor_rows = db
        .query("SELECT sensor_id, radio, last_seen_host_ms, last_heartbeat_host_ms, events, lock_state FROM sensors ORDER BY sensor_id", &[])
        .unwrap_or_default();
    let mut sensors = Vec::new();
    for r in sensor_rows {
        let sid_s = r[0].as_str().unwrap_or("").to_string();
        let radio = sensor_radio(&sid_s, r[1].as_str().unwrap_or("system"));
        let lock = r[5].as_str().unwrap_or("unknown");
        let obs = db
            .query_i64(
                "SELECT COUNT(*) FROM observations WHERE sensor_id=?1 AND event_kind='observation'",
                &[Value::Text(sid_s.clone())],
            )
            .unwrap_or(0);
        let state = if lock == "unlocked" || lock == "incomplete" { "degraded" } else { "ok" };
        sensors.push(Json::obj(vec![
            ("sensor_id", Json::str(sid_s.clone())),
            ("radio", Json::str(radio.clone())),
            ("name", Json::str(sensor_name(&radio))),
            ("state", Json::str(state)),
            ("observations", Json::int(obs)),
            ("events", text_val(&r[4])),
            ("lock_state", Json::str(lock)),
            (
                "note",
                Json::str(if sid_s == "kresteld" {
                    "Host daemon link status (generated by kresteld, not a radio)"
                } else {
                    "Recorded by kresteld from the live/replay input"
                }),
            ),
        ]));
    }

    let mut baseline_rows = db
        .query(
            "SELECT at_wall, target, action, original_urgency, original_confidence, original_event_type, original_headline, note FROM baseline_history ORDER BY id DESC LIMIT ?1",
            &[Value::Int(DASHBOARD_BASELINE_LIMIT)],
        )
        .unwrap_or_default();
    baseline_rows.reverse();
    let baseline = rows_to_json(
        baseline_rows,
        &["at_wall", "target", "action", "original_urgency", "original_confidence", "original_event_type", "original_headline", "note"],
    );
    let health = health_payload(db, data_dir);
    let storage = health.get("storage").cloned().unwrap_or(Json::Null);
    let idx_bytes = storage.get("incident_index_used_bytes").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let cap_bytes = storage.get("capture_ring_used_bytes").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let input_state = meta_value(db, "live_input_state").unwrap_or_else(|| "not_live".into());
    let loaded_observations = events.len() as i64;

    let mut d: Vec<(String, Json)> = vec![
        ("is_example_data".into(), Json::Bool(false)),
        ("schema_version".into(), Json::str("1.0")),
        (
            "session".into(),
            Json::obj(vec![
                ("session_id", Json::str(sid)),
                ("title", Json::str("kresteld recorded session")),
                ("place", Json::str("")),
                ("started_wall", started_wall.map(Json::str).unwrap_or(Json::Null)),
                ("duration_ms", Json::int((max_host - min_host).max(0))),
                ("clock_note", Json::str("Times from recorded wall_time when present.")),
            ]),
        ),
        ("host_clock_offsets_ms".into(), Json::obj(vec![])),
        ("events".into(), Json::Arr(events)),
        ("history_window".into(), Json::obj(vec![
            ("total_observations", Json::int(total_observations)),
            ("loaded_observations", Json::int(loaded_observations)),
            ("limit", Json::int(DASHBOARD_EVENT_LIMIT)),
            ("truncated", Json::Bool(total_observations > loaded_observations)),
        ])),
        ("incidents".into(), Json::Arr(incidents_json_for(db, Some(&event_ids)))),
        ("bookmarks".into(), Json::Arr(vec![])),
        ("coverage".into(), coverage_payload(db)),
        ("sensors".into(), Json::Arr(sensors)),
        (
            "health".into(),
            Json::obj(vec![
                (
                    "storage",
                    Json::obj(vec![
                        ("incident_index_reserved_mb", Json::int(256)),
                        ("incident_index_used_mb", Json::float((idx_bytes / 10485.76).round() / 100.0)),
                        ("capture_ring_limit_mb", Json::int(64)),
                        ("capture_ring_used_mb", Json::float((cap_bytes / 10485.76).round() / 100.0)),
                        ("capture_files_rotated", Json::int(0)),
                    ]),
                ),
                ("read_only", Json::Bool(true)),
                ("input_state", Json::str(input_state)),
            ]),
        ),
        ("baseline_history".into(), baseline),
    ];
    let rows = rows_to_json(sessions.clone(), &["session_id", "first_wall", "last_wall", "events"]);
    let inner = Json::Obj(d.clone());
    d.push(("source".into(), Json::str("kresteld")));
    d.push(("live".into(), Json::Bool(true)));
    d.push(("session_rows".into(), rows));
    d.push(("sessions".into(), Json::Arr(vec![inner])));
    Json::Obj(d)
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "txt" | "md" => "text/plain; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Serve a static file from web_dir with traversal protection.
pub fn static_response(web_dir: &Path, url_path: &str) -> Response {
    let decoded = percent_decode(url_path);
    if decoded.contains('\0') || decoded.contains('\\') {
        return Response::error(400, "Bad Request", "bad path");
    }
    let rel = decoded.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    if rel.split('/').any(|seg| seg == ".." || seg.starts_with('.')) {
        return Response::error(404, "Not Found", "not found");
    }
    let root = match std::fs::canonicalize(web_dir) {
        Ok(r) => r,
        Err(_) => return Response::error(404, "Not Found", "web directory not found"),
    };
    let candidate = root.join(rel);
    let real = match std::fs::canonicalize(&candidate) {
        Ok(r) => r,
        Err(_) => return Response::error(404, "Not Found", "not found"),
    };
    if !real.starts_with(&root) || !real.is_file() {
        return Response::error(404, "Not Found", "not found");
    }
    match std::fs::read(&real) {
        Ok(bytes) => {
            let mut r = Response::json(200, "OK", Json::Null);
            r.content_type = mime_for(&real);
            r.body.clear();
            r.raw_body = Some(bytes);
            r
        }
        Err(_) => Response::error(404, "Not Found", "not found"),
    }
}

#[derive(Clone, Debug, Default)]
pub struct ServeOptions {
    pub web_dir: Option<std::path::PathBuf>,
}
