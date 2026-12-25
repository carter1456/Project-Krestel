//! Stage 1 — Acquisition.
//!
//! Reads newline-delimited JSON (NDJSON v1.0) from stdin, a replay file, or any
//! reader (later: the krestel-rf USB serial link), and validates the versioned
//! envelope. Malformed, oversize, or unsupported lines never crash the daemon:
//! they are counted (parse_errors), kept for quarantine, and the reader moves on.
//!
//! This stage only reads. It never writes to a sensor and has no command channel.

use crate::json::Json;
use std::io::{self, BufRead};

/// Default maximum accepted line length (bytes, excluding the newline).
pub const DEFAULT_MAX_LINE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Green,
    Yellow,
    Orange,
    Red,
}

impl Urgency {
    pub fn parse(s: &str) -> Option<Urgency> {
        match s {
            "green" => Some(Urgency::Green),
            "yellow" => Some(Urgency::Yellow),
            "orange" => Some(Urgency::Orange),
            "red" => Some(Urgency::Red),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Urgency::Green => "green",
            Urgency::Yellow => "yellow",
            Urgency::Orange => "orange",
            Urgency::Red => "red",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Urgency::Green => "Green",
            Urgency::Yellow => "Yellow",
            Urgency::Orange => "Orange",
            Urgency::Red => "Red",
        }
    }
    pub fn rank(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    Low,
    Medium,
    High,
    Confirmed,
}

impl Confidence {
    pub fn parse(s: &str) -> Option<Confidence> {
        match s {
            "low" => Some(Confidence::Low),
            "medium" => Some(Confidence::Medium),
            "high" => Some(Confidence::High),
            "confirmed" => Some(Confidence::Confirmed),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Confidence::Low => "low",
            Confidence::Medium => "medium",
            Confidence::High => "high",
            Confidence::Confirmed => "confirmed",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Confidence::Low => "Low",
            Confidence::Medium => "Medium",
            Confidence::High => "High",
            Confidence::Confirmed => "Confirmed",
        }
    }
    pub fn rank(self) -> u8 {
        self as u8
    }
}

pub const EVENT_KINDS: [&str; 5] = ["observation", "heartbeat", "coverage", "gap", "status"];
pub const KNOWN_SENSORS: [&str; 5] = ["cell-diag0", "wifi-mon0", "esp32-cc1101", "esp32-ble0", "krestel-rf"];

/// A validated v1.0 event. The full parsed object is kept so unknown extra fields
/// inside radio_context / measurements survive (forward compatibility in v1.x).
#[derive(Clone, Debug)]
pub struct Event {
    pub schema_version: String,
    pub sensor_id: String,
    pub session_id: String,
    pub monotonic_ms: u64,
    pub wall_time: Option<String>,
    pub event_kind: String,
    pub radio: String,
    pub event_type: String,
    pub urgency: Urgency,
    pub observed_vs_inferred: String,
    pub reasons: Vec<String>,
    pub confidence: Confidence,
    pub raw: Json,
    pub raw_line: String,
}

impl Event {
    pub fn measurements(&self) -> Option<&Json> {
        self.raw.get("measurements")
    }
    pub fn radio_context(&self) -> Option<&Json> {
        self.raw.get("radio_context")
    }
    pub fn meas_str(&self, key: &str) -> Option<&str> {
        self.measurements().and_then(|m| m.get(key)).and_then(|v| v.as_str())
    }
    pub fn meas_f64(&self, key: &str) -> Option<f64> {
        self.measurements().and_then(|m| m.get(key)).and_then(|v| v.as_f64())
    }
    pub fn meas_bool(&self, key: &str) -> Option<bool> {
        self.measurements().and_then(|m| m.get(key)).and_then(|v| v.as_bool())
    }
    pub fn frequency_mhz(&self) -> Option<f64> {
        self.radio_context().and_then(|r| r.get("frequency_mhz")).and_then(|v| v.as_f64())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reject {
    pub reason: String,
    /// True when the line was rejected for exceeding the size limit.
    pub oversize: bool,
}

fn reject(reason: impl Into<String>) -> Reject {
    Reject { reason: reason.into(), oversize: false }
}

fn req_str<'a>(v: &'a Json, key: &str) -> Result<&'a str, Reject> {
    match v.get(key) {
        None => Err(reject(format!("missing required field '{}'", key))),
        Some(Json::Str(s)) => Ok(s.as_str()),
        Some(other) => Err(reject(format!("field '{}' must be a string, got {}", key, other.type_name()))),
    }
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.chars().any(|c| c.is_control())
}

/// Loose ISO-8601 check: date T time, with optional fraction and zone.
pub fn looks_like_iso8601(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 19 || b.len() > 40 {
        return false;
    }
    let digit = |i: usize| b[i].is_ascii_digit();
    (0..4).all(digit)
        && b[4] == b'-'
        && digit(5)
        && digit(6)
        && b[7] == b'-'
        && digit(8)
        && digit(9)
        && (b[10] == b'T' || b[10] == b't')
        && digit(11)
        && digit(12)
        && b[13] == b':'
        && digit(14)
        && digit(15)
        && b[16] == b':'
        && digit(17)
        && digit(18)
        && b[19..].iter().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'Z' | b'z' | b'+' | b'-' | b':'))
}

/// Parse and validate one NDJSON line.
pub fn parse_event_line(line: &str) -> Result<Event, Reject> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    if trimmed.trim().is_empty() {
        return Err(reject("empty line"));
    }
    let raw = Json::parse(trimmed).map_err(|e| reject(format!("invalid JSON: {}", e)))?;
    if !raw.is_object() {
        return Err(reject(format!("top-level value must be an object, got {}", raw.type_name())));
    }

    let schema_version = req_str(&raw, "schema_version")?.to_string();
    let major = schema_version.split('.').next().unwrap_or("");
    if major != "1" || !schema_version.contains('.') {
        return Err(reject(format!("unsupported schema_version '{}' (this build reads 1.x)", schema_version)));
    }

    let sensor_id = req_str(&raw, "sensor_id")?.to_string();
    if !valid_id(&sensor_id) {
        return Err(reject("field 'sensor_id' is empty, too long, or contains control characters"));
    }
    let session_id = req_str(&raw, "session_id")?.to_string();
    if !valid_id(&session_id) {
        return Err(reject("field 'session_id' is empty, too long, or contains control characters"));
    }

    let monotonic_ms = match raw.get("monotonic_ms") {
        None => return Err(reject("missing required field 'monotonic_ms'")),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| reject("field 'monotonic_ms' must be an unsigned integer"))?,
    };
    if monotonic_ms > i64::MAX as u64 {
        return Err(reject("field 'monotonic_ms' is out of range"));
    }

    let wall_time = match raw.get("wall_time") {
        None => return Err(reject("missing required field 'wall_time'")),
        Some(Json::Null) => None,
        Some(Json::Str(s)) if looks_like_iso8601(s) => Some(s.clone()),
        Some(Json::Str(_)) => return Err(reject("field 'wall_time' must be ISO-8601 or null")),
        Some(other) => return Err(reject(format!("field 'wall_time' must be a string or null, got {}", other.type_name()))),
    };

    let event_kind = req_str(&raw, "event_kind")?.to_string();
    if !EVENT_KINDS.contains(&event_kind.as_str()) {
        return Err(reject(format!("unknown event_kind '{}'", event_kind)));
    }

    let rc = raw.get("radio_context").ok_or_else(|| reject("missing required field 'radio_context'"))?;
    if !rc.is_object() {
        return Err(reject("field 'radio_context' must be an object"));
    }
    let radio = req_str(rc, "radio")?.to_string();
    if !valid_id(&radio) {
        return Err(reject("field 'radio_context.radio' is empty or invalid"));
    }

    let m = raw.get("measurements").ok_or_else(|| reject("missing required field 'measurements'"))?;
    if !m.is_object() {
        return Err(reject("field 'measurements' must be an object"));
    }

    let c = raw.get("classification").ok_or_else(|| reject("missing required field 'classification'"))?;
    if !c.is_object() {
        return Err(reject("field 'classification' must be an object"));
    }
    let event_type = req_str(c, "event_type")?.to_string();
    if !valid_id(&event_type) {
        return Err(reject("field 'classification.event_type' is empty or invalid"));
    }
    let urgency_s = req_str(c, "urgency")?;
    let urgency = Urgency::parse(urgency_s).ok_or_else(|| reject(format!("unknown urgency '{}'", urgency_s)))?;
    let observed_vs_inferred = req_str(c, "observed_vs_inferred")?.to_string();
    if observed_vs_inferred != "observed" && observed_vs_inferred != "inferred" {
        return Err(reject(format!("unknown observed_vs_inferred '{}'", observed_vs_inferred)));
    }
    let reasons = match c.get("reasons") {
        None => return Err(reject("missing required field 'classification.reasons'")),
        Some(Json::Arr(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for r in a {
                match r.as_str() {
                    Some(s) => out.push(s.to_string()),
                    None => return Err(reject("'classification.reasons' must be an array of strings")),
                }
            }
            out
        }
        Some(_) => return Err(reject("'classification.reasons' must be an array")),
    };

    let conf_s = req_str(&raw, "confidence")?;
    let confidence = Confidence::parse(conf_s).ok_or_else(|| reject(format!("unknown confidence '{}'", conf_s)))?;

    Ok(Event {
        schema_version,
        sensor_id,
        session_id,
        monotonic_ms,
        wall_time,
        event_kind,
        radio,
        event_type,
        urgency,
        observed_vs_inferred,
        reasons,
        confidence,
        raw,
        raw_line: trimmed.to_string(),
    })
}

/// One line read from a source.
#[derive(Debug)]
pub enum LineItem {
    Line { number: u64, text: String },
    /// Exceeded the size limit; bytes were discarded up to the newline.
    Oversize { number: u64, bytes: usize, prefix: String },
    InvalidUtf8 { number: u64, bytes: usize, lossy: String },
}

/// Streaming line reader that never buffers more than max_line + 1 bytes of a
/// line, so a broken sensor cannot exhaust memory with one huge line.
pub struct LineReader<R: BufRead> {
    inner: R,
    max_line: usize,
    number: u64,
}

impl<R: BufRead> LineReader<R> {
    pub fn new(inner: R, max_line: usize) -> Self {
        LineReader { inner, max_line: max_line.max(1), number: 0 }
    }

    pub fn next_line(&mut self) -> io::Result<Option<LineItem>> {
        let mut buf: Vec<u8> = Vec::new();
        let mut total = 0usize;
        let mut oversize = false;
        let mut saw_any = false;
        loop {
            let available = self.inner.fill_buf()?;
            if available.is_empty() {
                break; // EOF
            }
            saw_any = true;
            let nl = available.iter().position(|&b| b == b'\n');
            let take = nl.map(|p| p + 1).unwrap_or(available.len());
            let chunk = &available[..take];
            let content_len = if nl.is_some() { take - 1 } else { take };
            total += content_len;
            if !oversize {
                if buf.len() + content_len > self.max_line {
                    oversize = true;
                    buf.truncate(self.max_line.min(buf.len()));
                } else {
                    buf.extend_from_slice(&chunk[..content_len]);
                }
            }
            self.inner.consume(take);
            if nl.is_some() {
                break;
            }
        }
        if !saw_any {
            return Ok(None);
        }
        self.number += 1;
        let number = self.number;
        if oversize {
            let prefix = String::from_utf8_lossy(&buf[..buf.len().min(256)]).into_owned();
            return Ok(Some(LineItem::Oversize { number, bytes: total, prefix }));
        }
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        match String::from_utf8(buf) {
            Ok(text) => Ok(Some(LineItem::Line { number, text })),
            Err(e) => {
                let bytes = e.as_bytes().len();
                let lossy = String::from_utf8_lossy(e.as_bytes()).into_owned();
                Ok(Some(LineItem::InvalidUtf8 { number, bytes, lossy }))
            }
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct AcquisitionStats {
    pub lines_read: u64,
    pub events_ok: u64,
    pub parse_errors: u64,
    pub oversize_lines: u64,
    pub blank_lines: u64,
}

#[derive(Debug)]
pub enum Acquired {
    Event(Event),
    Blank,
    Rejected { reject: Reject, raw: String, line_number: u64 },
}

pub struct Acquisition<R: BufRead> {
    reader: LineReader<R>,
    pub stats: AcquisitionStats,
}

impl<R: BufRead> Acquisition<R> {
    pub fn new(inner: R, max_line: usize) -> Self {
        Acquisition { reader: LineReader::new(inner, max_line), stats: AcquisitionStats::default() }
    }

    pub fn next(&mut self) -> io::Result<Option<Acquired>> {
        let item = match self.reader.next_line()? {
            None => return Ok(None),
            Some(i) => i,
        };
        self.stats.lines_read += 1;
        Ok(Some(match item {
            LineItem::Line { number, text } => {
                if text.trim().is_empty() {
                    self.stats.blank_lines += 1;
                    Acquired::Blank
                } else {
                    match parse_event_line(&text) {
                        Ok(ev) => {
                            self.stats.events_ok += 1;
                            Acquired::Event(ev)
                        }
                        Err(r) => {
                            self.stats.parse_errors += 1;
                            Acquired::Rejected { reject: r, raw: text, line_number: number }
                        }
                    }
                }
            }
            LineItem::Oversize { number, bytes, prefix } => {
                self.stats.parse_errors += 1;
                self.stats.oversize_lines += 1;
                Acquired::Rejected {
                    reject: Reject { reason: format!("line exceeds size limit ({} bytes)", bytes), oversize: true },
                    raw: prefix,
                    line_number: number,
                }
            }
            LineItem::InvalidUtf8 { number, bytes, lossy } => {
                self.stats.parse_errors += 1;
                Acquired::Rejected {
                    reject: reject(format!("line is not valid UTF-8 ({} bytes)", bytes)),
                    raw: lossy,
                    line_number: number,
                }
            }
        }))
    }
}
