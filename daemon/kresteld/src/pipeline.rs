//! Pipeline wiring the four stages plus the pocket alert engine and storage.

use crate::acquisition::{Acquired, Acquisition, Event, DEFAULT_MAX_LINE_BYTES};
use crate::alerts::{AlertAction, AlertConfig, AlertEngine, AlertInput};
use crate::classification::classify;
use crate::detection::{detect, lock_report, Detection, LockReport};
use crate::incidents::{Correlator, Member};
use crate::json::Json;
use crate::sqlite::Value;
use crate::storage::{quota_status, CaptureRing, QuotaStatus, Store};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct PipelineConfig {
    pub window_ms: u64,
    pub max_line_bytes: usize,
    pub capture_limit_bytes: u64,
    pub capture_segment_bytes: u64,
    pub reserved_metadata_bytes: u64,
    pub alerts: AlertConfig,
    /// Local minute-of-day used for quiet-hours checks during replay.
    pub local_minute: u16,
    /// Optional per-sensor clock offsets onto the host monotonic clock.
    pub clock_offsets_ms: HashMap<String, i64>,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        PipelineConfig {
            window_ms: 15_000,
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            capture_limit_bytes: 64 * 1024 * 1024,
            capture_segment_bytes: 4 * 1024 * 1024,
            reserved_metadata_bytes: 256 * 1024 * 1024,
            alerts: AlertConfig::default(),
            local_minute: 12 * 60,
            clock_offsets_ms: HashMap::new(),
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct Summary {
    pub lines_read: u64,
    pub events_ok: u64,
    pub parse_errors: u64,
    pub observations_stored: u64,
    pub incidents: u64,
    pub alerts_delivered: u64,
    pub alerts_suppressed: u64,
    pub capture_files_rotated: u64,
}

pub struct Pipeline {
    pub cfg: PipelineConfig,
    pub store: Store,
    pub captures: CaptureRing,
    pub correlator: Correlator,
    pub alerts: AlertEngine,
    pub summary: Summary,
    ingest_seq: i64,
    last_mono: HashMap<String, u64>,
    clock_segment: HashMap<String, u64>,
    printed: Vec<String>,
    /// Live mode: correlator incident temp id -> persisted SQLite incident id.
    live_incident_ids: HashMap<i64, i64>,
    live_line_number: u64,
}

impl Pipeline {
    pub fn open(data_dir: &Path, cfg: PipelineConfig) -> io::Result<Pipeline> {
        let store = Store::open(data_dir)?;
        let captures = CaptureRing::open(data_dir, cfg.capture_limit_bytes, cfg.capture_segment_bytes)?;
        let correlator = Correlator::new(cfg.window_ms);
        let alerts = AlertEngine::new(cfg.alerts.clone());
        Ok(Pipeline {
            cfg,
            store,
            captures,
            correlator,
            alerts,
            summary: Summary::default(),
            ingest_seq: 0,
            last_mono: HashMap::new(),
            clock_segment: HashMap::new(),
            printed: Vec::new(),
            live_incident_ids: HashMap::new(),
            live_line_number: 0,
        })
    }

    pub fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed)
    }

    fn host_ms(&mut self, ev: &Event) -> u64 {
        let key = ev.sensor_id.clone();
        if let Some(prev) = self.last_mono.get(&key) {
            if ev.monotonic_ms + 1000 < *prev {
                *self.clock_segment.entry(key.clone()).or_insert(0) += 1;
            }
        }
        self.last_mono.insert(key.clone(), ev.monotonic_ms);
        let off = self.cfg.clock_offsets_ms.get(&key).copied().unwrap_or(0);
        let v = ev.monotonic_ms as i64 + off;
        if v < 0 { 0 } else { v as u64 }
    }

    pub fn ingest_reader<R: BufRead>(&mut self, reader: R) -> io::Result<()> {
        let mut acq = Acquisition::new(reader, self.cfg.max_line_bytes);
        self.store.begin_batch().map_err(sql_io)?;
        while let Some(item) = acq.next()? {
            match item {
                Acquired::Blank => {}
                Acquired::Event(ev) => self.handle_event(ev)?,
                Acquired::Rejected { reject, raw, line_number } => {
                    self.captures.append_line(&raw)?;
                    self.store
                        .db
                        .execute(
                            "INSERT INTO quarantine(line_number, reason, raw_prefix) VALUES (?1, ?2, ?3)",
                            &[
                                Value::Int(line_number as i64),
                                Value::Text(reject.reason.clone()),
                                Value::Text(raw.chars().take(512).collect()),
                            ],
                        )
                        .map_err(sql_io)?;
                    self.store.note_write().map_err(sql_io)?;
                    self.printed.push(format!("quarantine line {}: {}", line_number, reject.reason));
                }
            }
        }
        self.summary.lines_read = acq.stats.lines_read;
        self.summary.events_ok = acq.stats.events_ok;
        self.summary.parse_errors = acq.stats.parse_errors;
        self.finish()?;
        Ok(())
    }

    fn handle_event(&mut self, ev: Event) -> io::Result<()> {
        self.captures.append_line(&ev.raw_line)?;
        let host = self.host_ms(&ev);
        let det: Detection = detect(&ev, host);
        let cls = classify(&ev, &det);
        self.ingest_seq += 1;

        self.store
            .db
            .execute(
                "INSERT INTO sessions(session_id, first_wall, last_wall, events) VALUES (?1, ?2, ?2, 1)
                 ON CONFLICT(session_id) DO UPDATE SET events = events + 1, last_wall = COALESCE(excluded.last_wall, last_wall)",
                &[Value::Text(ev.session_id.clone()), Value::opt_text(ev.wall_time.as_deref())],
            )
            .map_err(sql_io)?;

        let reasons = Json::Arr(ev.reasons.iter().cloned().map(Json::Str).collect()).dump();
        let notes = Json::Arr(det.notes.iter().cloned().map(Json::Str).collect()).dump();
        self.store
            .db
            .execute(
                "INSERT INTO observations(session_id, sensor_id, monotonic_ms, host_ms, wall_time, event_kind, radio, event_type, urgency, confidence, observed_vs_inferred, headline, family, alertable, reasons_json, notes_json, raw_json, ingest_seq)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
                &[
                    Value::Text(ev.session_id.clone()),
                    Value::Text(ev.sensor_id.clone()),
                    Value::Int(ev.monotonic_ms as i64),
                    Value::Int(host as i64),
                    Value::opt_text(ev.wall_time.as_deref()),
                    Value::Text(ev.event_kind.clone()),
                    Value::Text(ev.radio.clone()),
                    Value::Text(ev.event_type.clone()),
                    Value::Text(cls.urgency.as_str().into()),
                    Value::Text(cls.confidence.as_str().into()),
                    Value::Text(ev.observed_vs_inferred.clone()),
                    Value::Text(cls.headline.clone()),
                    Value::Text(det.family.as_str().into()),
                    Value::Int(if det.alertable { 1 } else { 0 }),
                    Value::Text(reasons),
                    Value::Text(notes),
                    Value::Text(ev.raw.dump()),
                    Value::Int(self.ingest_seq),
                ],
            )
            .map_err(sql_io)?;
        let obs_id = self.store.db.last_insert_rowid();
        self.summary.observations_stored += 1;
        self.store.note_write().map_err(sql_io)?;

        let lock_state = match lock_report(&ev) {
            LockReport::Locked => "locked",
            LockReport::Unlocked(_) => "unlocked",
            LockReport::Incomplete(_) => "incomplete",
            LockReport::NotReported => "unknown",
        };
        let hb = if ev.event_kind == "heartbeat" { Some(host as i64) } else { None };
        self.store
            .db
            .execute(
                "INSERT INTO sensors(sensor_id, radio, last_seen_host_ms, last_heartbeat_host_ms, events, lock_state)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5)
                 ON CONFLICT(sensor_id) DO UPDATE SET
                   last_seen_host_ms=excluded.last_seen_host_ms,
                   last_heartbeat_host_ms=COALESCE(excluded.last_heartbeat_host_ms, sensors.last_heartbeat_host_ms),
                   events=sensors.events+1,
                   lock_state=CASE WHEN excluded.lock_state='unknown' THEN sensors.lock_state ELSE excluded.lock_state END",
                &[
                    Value::Text(ev.sensor_id.clone()),
                    Value::Text(ev.radio.clone()),
                    Value::Int(host as i64),
                    hb.map(Value::Int).unwrap_or(Value::Null),
                    Value::Text(lock_state.into()),
                ],
            )
            .map_err(sql_io)?;

        if det.alertable {
            let idx = self.correlator.add(
                &ev.session_id,
                Member {
                    observation_id: obs_id,
                    host_ms: host,
                    radio: ev.radio.clone(),
                    sensor_id: ev.sensor_id.clone(),
                    event_type: ev.event_type.clone(),
                    family: det.family,
                    urgency: cls.urgency,
                    confidence: cls.confidence,
                    headline: cls.headline.clone(),
                },
            );
            {
                let inc = &mut self.correlator.incidents_mut()[idx];
                Correlator::note_cross_radio(inc);
            }
            let inc = self.correlator.incidents()[idx].clone();
            let key = format!("inc:{}:{}", inc.session_id, inc.start_host_ms);
            let action = self.alerts.evaluate(AlertInput {
                key,
                incident_id: Some(inc.id),
                observation_id: Some(obs_id),
                host_ms: host,
                local_minute: self.cfg.local_minute,
                urgency: inc.urgency,
                confidence: inc.confidence,
                headline: inc.headline.clone(),
            });
            self.record_alert(&action)?;
            self.printed.push(format!(
                "obs#{} {} | {} / {} | {} | alert: {} | haptic: {} | led: {}{}",
                obs_id,
                ev.sensor_id,
                cls.urgency.label(),
                cls.confidence.label(),
                cls.headline,
                if action.delivered { "fired" } else { "suppressed" },
                action.haptic_text(),
                action.led,
                action
                    .suppressed_reason
                    .as_ref()
                    .map(|r| format!(" ({})", r))
                    .unwrap_or_default()
            ));
        } else {
            self.printed.push(format!(
                "obs#{} {} | {} / {} | {} | stored",
                obs_id,
                ev.sensor_id,
                cls.urgency.label(),
                cls.confidence.label(),
                cls.headline
            ));
        }
        Ok(())
    }

    fn record_alert(&mut self, action: &AlertAction) -> io::Result<()> {
        if action.delivered {
            self.summary.alerts_delivered += 1;
        } else {
            self.summary.alerts_suppressed += 1;
        }
        self.store
            .db
            .execute(
                "INSERT INTO alerts(incident_id, observation_id, host_ms, urgency, confidence, headline, profile, delivered, suppressed_reason, action_json)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                &[
                    Value::Null,
                    action.observation_id.map(Value::Int).unwrap_or(Value::Null),
                    Value::Int(action.host_ms as i64),
                    Value::Text(action.urgency.as_str().into()),
                    Value::Text(action.confidence.as_str().into()),
                    Value::Text(action.headline.clone()),
                    Value::Text(action.profile.as_str().into()),
                    Value::Int(if action.delivered { 1 } else { 0 }),
                    action.suppressed_reason.clone().map(Value::Text).unwrap_or(Value::Null),
                    Value::Text(action.to_json().dump()),
                ],
            )
            .map_err(sql_io)?;
        self.store.note_write().map_err(sql_io)?;
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        // Persist grouped incidents. Raw observations are already stored.
        let incidents: Vec<_> = self.correlator.incidents().to_vec();
        for inc in incidents {
            let radios = Json::Arr(inc.radios.iter().cloned().map(Json::Str).collect()).dump();
            let reasons = Json::Arr(inc.reasons.iter().cloned().map(Json::Str).collect()).dump();
            self.store
                .db
                .execute(
                    "INSERT INTO incidents(session_id, start_host_ms, end_host_ms, urgency, confidence, event_type, family, headline, radios_json, reasons_json, observation_count, acknowledged)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                    &[
                        Value::Text(inc.session_id.clone()),
                        Value::Int(inc.start_host_ms as i64),
                        Value::Int(inc.end_host_ms as i64),
                        Value::Text(inc.urgency.as_str().into()),
                        Value::Text(inc.confidence.as_str().into()),
                        Value::Text(inc.event_type.clone()),
                        Value::Text(inc.family.as_str().into()),
                        Value::Text(inc.headline.clone()),
                        Value::Text(radios),
                        Value::Text(reasons),
                        Value::Int(inc.members.len() as i64),
                        Value::Int(if inc.acknowledged { 1 } else { 0 }),
                    ],
                )
                .map_err(sql_io)?;
            let iid = self.store.db.last_insert_rowid();
            for m in &inc.members {
                self.store
                    .db
                    .execute(
                        "INSERT OR IGNORE INTO incident_members(incident_id, observation_id) VALUES (?1, ?2)",
                        &[Value::Int(iid), Value::Int(*m)],
                    )
                    .map_err(sql_io)?;
            }
        }
        self.store.flush().map_err(sql_io)?;
        self.captures.flush()?;
        self.summary.incidents = self.store.count("incidents").max(0) as u64;
        self.summary.capture_files_rotated = self.captures.rotated_files;
        self.store.set_meta("parse_errors", &self.summary.parse_errors.to_string()).map_err(sql_io)?;
        self.store
            .set_meta("correlation_window_ms", &self.cfg.window_ms.to_string())
            .map_err(sql_io)?;
        Ok(())
    }


    // ---------------------------------------------------------------- live mode
    //
    // Live mode feeds complete NDJSON lines one at a time (from a read-only serial
    // device, FIFO, or PTY) and periodically publishes incidents so the read-only
    // API and dashboard see them while the stream is still running. Replay keeps
    // its original behavior: incidents are written once, at end of input.

    pub fn begin_live(&mut self) -> io::Result<()> {
        let max_seq = self.store.db.query_i64("SELECT COALESCE(MAX(ingest_seq), 0) FROM observations", &[]).unwrap_or(0);
        self.ingest_seq = max_seq;
        self.store.begin_batch().map_err(sql_io)
    }

    /// Ingest one complete line (newline already stripped). Never fails on bad input.
    pub fn ingest_live_line(&mut self, line: &str) -> io::Result<()> {
        self.live_line_number += 1;
        let number = self.live_line_number;
        self.summary.lines_read += 1;
        if line.trim().is_empty() {
            return Ok(());
        }
        if line.len() > self.cfg.max_line_bytes {
            self.summary.parse_errors += 1;
            let prefix: String = line.chars().take(256).collect();
            return self.quarantine_line(number, &format!("line exceeds size limit ({} bytes)", line.len()), &prefix);
        }
        match crate::acquisition::parse_event_line(line) {
            Ok(ev) => {
                self.summary.events_ok += 1;
                self.handle_event(ev)
            }
            Err(r) => {
                self.summary.parse_errors += 1;
                self.quarantine_line(number, &r.reason, line)
            }
        }
    }

    fn quarantine_line(&mut self, line_number: u64, reason: &str, raw: &str) -> io::Result<()> {
        self.captures.append_line(raw)?;
        self.store
            .db
            .execute(
                "INSERT INTO quarantine(line_number, reason, raw_prefix) VALUES (?1, ?2, ?3)",
                &[
                    Value::Int(line_number as i64),
                    Value::Text(reason.to_string()),
                    Value::Text(raw.chars().take(512).collect()),
                ],
            )
            .map_err(sql_io)?;
        self.store.note_write().map_err(sql_io)?;
        self.printed.push(format!("quarantine line {}: {}", line_number, reason));
        Ok(())
    }

    /// Record a host-generated link status/gap event (input connected, disconnected,
    /// missing, partial line dropped). Generated by kresteld itself; nothing is sent
    /// to the sensor.
    pub fn record_link_event(&mut self, kind: &str, event_type: &str, monotonic_ms: u64, wall: Option<&str>, path: &str, reason: &str) -> io::Result<()> {
        let line = Json::obj(vec![
            ("schema_version", Json::str("1.0")),
            ("sensor_id", Json::str("kresteld")),
            ("session_id", Json::str("kresteld-link")),
            ("monotonic_ms", Json::uint(monotonic_ms)),
            ("wall_time", wall.map(Json::str).unwrap_or(Json::Null)),
            ("event_kind", Json::str(kind)),
            ("radio_context", Json::obj(vec![("radio", Json::str("system"))])),
            (
                "measurements",
                Json::obj(vec![
                    ("input_path", Json::str(path)),
                    ("host_generated", Json::Bool(true)),
                    ("direction", Json::str("read_only")),
                ]),
            ),
            (
                "classification",
                Json::obj(vec![
                    ("event_type", Json::str(event_type)),
                    ("urgency", Json::str("green")),
                    ("observed_vs_inferred", Json::str("observed")),
                    ("reasons", Json::Arr(vec![Json::str(reason)])),
                ]),
            ),
            ("confidence", Json::str("high")),
        ])
        .dump();
        self.ingest_live_line(&line)
    }

    /// Upsert grouped incidents and commit, so readers see current data.
    pub fn publish_live(&mut self) -> io::Result<()> {
        let incidents: Vec<_> = self.correlator.incidents().to_vec();
        for inc in incidents {
            let radios = Json::Arr(inc.radios.iter().cloned().map(Json::Str).collect()).dump();
            let reasons = Json::Arr(inc.reasons.iter().cloned().map(Json::Str).collect()).dump();
            let vals = [
                Value::Text(inc.session_id.clone()),
                Value::Int(inc.start_host_ms as i64),
                Value::Int(inc.end_host_ms as i64),
                Value::Text(inc.urgency.as_str().into()),
                Value::Text(inc.confidence.as_str().into()),
                Value::Text(inc.event_type.clone()),
                Value::Text(inc.family.as_str().into()),
                Value::Text(inc.headline.clone()),
                Value::Text(radios),
                Value::Text(reasons),
                Value::Int(inc.members.len() as i64),
            ];
            let iid = match self.live_incident_ids.get(&inc.id).copied() {
                Some(iid) => {
                    let mut v = vals.to_vec();
                    v.push(Value::Int(iid));
                    self.store
                        .db
                        .execute(
                            "UPDATE incidents SET session_id=?1, start_host_ms=?2, end_host_ms=?3, urgency=?4, confidence=?5, event_type=?6, family=?7, headline=?8, radios_json=?9, reasons_json=?10, observation_count=?11 WHERE id=?12",
                            &v,
                        )
                        .map_err(sql_io)?;
                    iid
                }
                None => {
                    self.store
                        .db
                        .execute(
                            "INSERT INTO incidents(session_id, start_host_ms, end_host_ms, urgency, confidence, event_type, family, headline, radios_json, reasons_json, observation_count, acknowledged)
                             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0)",
                            &vals,
                        )
                        .map_err(sql_io)?;
                    let iid = self.store.db.last_insert_rowid();
                    self.live_incident_ids.insert(inc.id, iid);
                    iid
                }
            };
            for m in &inc.members {
                self.store
                    .db
                    .execute(
                        "INSERT OR IGNORE INTO incident_members(incident_id, observation_id) VALUES (?1, ?2)",
                        &[Value::Int(iid), Value::Int(*m)],
                    )
                    .map_err(sql_io)?;
            }
        }
        self.store.set_meta("parse_errors", &self.summary.parse_errors.to_string()).map_err(sql_io)?;
        self.store.flush().map_err(sql_io)?;
        self.captures.flush()?;
        self.summary.incidents = self.store.count("incidents").max(0) as u64;
        self.store.begin_batch().map_err(sql_io)?;
        Ok(())
    }

    pub fn set_live_meta(&mut self, key: &str, value: &str) -> io::Result<()> {
        self.store.set_meta(key, value).map_err(sql_io)?;
        self.store.flush().map_err(sql_io)?;
        self.store.begin_batch().map_err(sql_io)
    }

    pub fn finish_live(&mut self) -> io::Result<()> {
        self.publish_live()?;
        self.store.flush().map_err(sql_io)
    }

    pub fn quota(&self) -> QuotaStatus {
        quota_status(&self.store, &self.captures, self.cfg.reserved_metadata_bytes)
    }

    pub fn write_summary(&self, out: &mut dyn Write) -> io::Result<()> {
        let q = self.quota();
        writeln!(out, "lines_read: {}", self.summary.lines_read)?;
        writeln!(out, "events_ok: {}", self.summary.events_ok)?;
        writeln!(out, "parse_errors: {}", self.summary.parse_errors)?;
        writeln!(out, "observations_stored: {}", self.store.count("observations"))?;
        writeln!(out, "incidents: {}", self.store.count("incidents"))?;
        writeln!(out, "quarantine: {}", self.store.count("quarantine"))?;
        writeln!(out, "alerts_delivered: {}", self.summary.alerts_delivered)?;
        writeln!(out, "alerts_suppressed: {}", self.summary.alerts_suppressed)?;
        writeln!(out, "baseline_history: {}", self.store.count("baseline_history"))?;
        writeln!(out, "sqlite_journal_mode: {}", self.store.journal_mode())?;
        writeln!(out, "sqlite_foreign_keys: {}", if self.store.foreign_keys_on() { "on" } else { "off" })?;
        writeln!(out, "index_bytes: {}", q.index_bytes)?;
        writeln!(out, "reserved_metadata_bytes: {}", q.reserved_bytes)?;
        writeln!(out, "index_within_reserved: {}", q.index_within_reserved)?;
        writeln!(out, "capture_bytes: {}", q.capture_bytes)?;
        writeln!(out, "capture_files_rotated: {}", self.captures.rotated_files)?;
        writeln!(out, "headroom_ok: {}", q.headroom_ok)?;
        Ok(())
    }
}

fn sql_io(e: crate::sqlite::SqlError) -> io::Error {
    io::Error::new(io::ErrorKind::Other, e.to_string())
}
