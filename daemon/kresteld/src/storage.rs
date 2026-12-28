//! Stage 4b — Safe storage.
//!
//! * SQLite in WAL mode holds the parsed index: sessions, observations, incidents,
//!   incident members, baseline feedback history, quarantined lines, alerts, sensors.
//! * Raw capture files (NDJSON, and later QMDL/PCAP) live in a separate directory and
//!   are rotated independently by size.
//! * A reserved metadata headroom quota keeps space for the incident index.
//! * Capture rotation only ever deletes files inside the captures directory whose
//!   names match the capture patterns. It never opens, deletes, or modifies the
//!   SQLite database or its WAL/SHM files.

use crate::sqlite::{Db, SqlResult, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
  session_id TEXT PRIMARY KEY,
  first_wall TEXT,
  last_wall TEXT,
  events INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS observations (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  sensor_id TEXT NOT NULL,
  monotonic_ms INTEGER NOT NULL,
  host_ms INTEGER NOT NULL,
  wall_time TEXT,
  event_kind TEXT NOT NULL,
  radio TEXT NOT NULL,
  event_type TEXT NOT NULL,
  urgency TEXT NOT NULL,
  confidence TEXT NOT NULL,
  observed_vs_inferred TEXT NOT NULL,
  headline TEXT NOT NULL,
  family TEXT NOT NULL,
  alertable INTEGER NOT NULL DEFAULT 0,
  reasons_json TEXT NOT NULL,
  notes_json TEXT NOT NULL,
  raw_json TEXT NOT NULL,
  ingest_seq INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_obs_session_host ON observations(session_id, host_ms);
CREATE INDEX IF NOT EXISTS idx_obs_host_id ON observations(host_ms, id);
CREATE INDEX IF NOT EXISTS idx_obs_radio ON observations(radio);
CREATE TABLE IF NOT EXISTS incidents (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  start_host_ms INTEGER NOT NULL,
  end_host_ms INTEGER NOT NULL,
  urgency TEXT NOT NULL,
  confidence TEXT NOT NULL,
  event_type TEXT NOT NULL,
  family TEXT NOT NULL,
  headline TEXT NOT NULL,
  radios_json TEXT NOT NULL,
  reasons_json TEXT NOT NULL,
  observation_count INTEGER NOT NULL DEFAULT 0,
  acknowledged INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_incident_start_id ON incidents(start_host_ms, id);
CREATE TABLE IF NOT EXISTS incident_members (
  incident_id INTEGER NOT NULL REFERENCES incidents(id),
  observation_id INTEGER NOT NULL REFERENCES observations(id),
  PRIMARY KEY (incident_id, observation_id)
);
CREATE TABLE IF NOT EXISTS baseline_history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  observation_id INTEGER REFERENCES observations(id),
  incident_id INTEGER REFERENCES incidents(id),
  at_wall TEXT NOT NULL,
  target TEXT NOT NULL,
  action TEXT NOT NULL,
  original_urgency TEXT NOT NULL,
  original_confidence TEXT NOT NULL,
  original_event_type TEXT NOT NULL,
  original_headline TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS quarantine (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  line_number INTEGER NOT NULL,
  reason TEXT NOT NULL,
  raw_prefix TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS alerts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  incident_id INTEGER,
  observation_id INTEGER,
  host_ms INTEGER NOT NULL,
  urgency TEXT NOT NULL,
  confidence TEXT NOT NULL,
  headline TEXT NOT NULL,
  profile TEXT NOT NULL,
  delivered INTEGER NOT NULL,
  suppressed_reason TEXT,
  action_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sensors (
  sensor_id TEXT PRIMARY KEY,
  radio TEXT NOT NULL,
  last_seen_host_ms INTEGER NOT NULL,
  last_heartbeat_host_ms INTEGER,
  events INTEGER NOT NULL DEFAULT 0,
  lock_state TEXT NOT NULL DEFAULT 'unknown',
  note TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
"#;

pub struct Store {
    pub db: Db,
    pub root: PathBuf,
    pub index_dir: PathBuf,
    pub db_path: PathBuf,
    pending: usize,
    pub batch_size: usize,
    in_txn: bool,
}

impl Store {
    pub fn open(root: &Path) -> io::Result<Store> {
        let index_dir = root.join("index");
        fs::create_dir_all(&index_dir)?;
        fs::create_dir_all(root.join("captures"))?;
        fs::create_dir_all(root.join("quarantine"))?;
        let db_path = index_dir.join("krestel.sqlite");
        let db = Db::open(&db_path).map_err(sql_io)?;
        db.exec("PRAGMA journal_mode=WAL;").map_err(sql_io)?;
        db.exec("PRAGMA foreign_keys=ON;").map_err(sql_io)?;
        db.exec("PRAGMA synchronous=NORMAL;").map_err(sql_io)?;
        db.exec(SCHEMA).map_err(sql_io)?;
        Ok(Store { db, root: root.to_path_buf(), index_dir, db_path, pending: 0, batch_size: 64, in_txn: false })
    }

    pub fn journal_mode(&self) -> String {
        self.db.query_string("PRAGMA journal_mode").unwrap_or_default()
    }
    pub fn foreign_keys_on(&self) -> bool {
        self.db.query_i64("PRAGMA foreign_keys", &[]).unwrap_or(0) == 1
    }

    pub fn begin_batch(&mut self) -> SqlResult<()> {
        if !self.in_txn {
            self.db.begin()?;
            self.in_txn = true;
        }
        Ok(())
    }

    pub fn note_write(&mut self) -> SqlResult<()> {
        self.pending += 1;
        if self.pending >= self.batch_size {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> SqlResult<()> {
        if self.in_txn {
            self.db.commit()?;
            self.in_txn = false;
        }
        self.pending = 0;
        Ok(())
    }

    pub fn count(&self, table: &str) -> i64 {
        // table names are internal constants only
        let sql = format!("SELECT COUNT(*) FROM {}", table);
        self.db.query_i64(&sql, &[]).unwrap_or(-1)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> SqlResult<()> {
        self.db.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            &[Value::Text(key.into()), Value::Text(value.into())],
        )?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Option<String> {
        self.db
            .query("SELECT value FROM meta WHERE key=?1", &[Value::Text(key.into())])
            .ok()
            .and_then(|r| r.first().and_then(|row| row.first()).and_then(|v| v.as_str().map(|s| s.to_string())))
    }

    /// Mark an observation as expected. Appends a timestamped history row and never
    /// changes the observation's original urgency, confidence, event_type or headline.
    pub fn mark_expected(&mut self, observation_id: i64, at_wall: &str, note: &str) -> SqlResult<i64> {
        let rows = self.db.query(
            "SELECT urgency, confidence, event_type, headline, sensor_id FROM observations WHERE id=?1",
            &[Value::Int(observation_id)],
        )?;
        let row = rows.first().ok_or_else(|| crate::sqlite::SqlError { message: "observation not found".into() })?;
        let g = |i: usize| row.get(i).and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.db.execute(
            "INSERT INTO baseline_history(observation_id, at_wall, target, action, original_urgency, original_confidence, original_event_type, original_headline, note)
             VALUES (?1, ?2, ?3, 'marked_expected', ?4, ?5, ?6, ?7, ?8)",
            &[
                Value::Int(observation_id),
                Value::Text(at_wall.into()),
                Value::Text(g(4)),
                Value::Text(g(0)),
                Value::Text(g(1)),
                Value::Text(g(2)),
                Value::Text(g(3)),
                Value::Text(note.into()),
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn index_bytes(&self) -> u64 {
        let mut total = 0;
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{}", self.db_path.display(), suffix));
            if let Ok(m) = fs::metadata(&p) {
                total += m.len();
            }
        }
        total
    }
}

fn sql_io(e: crate::sqlite::SqlError) -> io::Error {
    io::Error::new(io::ErrorKind::Other, e.to_string())
}

pub fn is_capture_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext_ok = lower.ends_with(".ndjson") || lower.ends_with(".qmdl") || lower.ends_with(".pcap");
    let safe = !name.contains('/') && !name.contains('\\') && name != "." && name != "..";
    ext_ok && safe && !lower.contains(".sqlite")
}

#[derive(Clone, Debug)]
pub struct CaptureFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
}

#[derive(Clone, Debug, Default)]
pub struct RotationReport {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub deleted: Vec<String>,
    pub limit_bytes: u64,
}

pub struct CaptureRing {
    pub dir: PathBuf,
    pub limit_bytes: u64,
    pub segment_bytes: u64,
    current: Option<File>,
    current_path: Option<PathBuf>,
    current_bytes: u64,
    seq: u64,
    pub rotated_files: u64,
    pub bytes_written: u64,
    pub writes_skipped_for_headroom: u64,
}

impl CaptureRing {
    pub fn open(root: &Path, limit_bytes: u64, segment_bytes: u64) -> io::Result<CaptureRing> {
        let dir = root.join("captures");
        fs::create_dir_all(&dir)?;
        let mut seq = 0;
        for f in list_captures(&dir)? {
            if let Some(n) = f
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("raw-"))
                .and_then(|s| s.strip_suffix(".ndjson"))
                .and_then(|s| s.parse::<u64>().ok())
            {
                seq = seq.max(n);
            }
        }
        Ok(CaptureRing {
            dir,
            limit_bytes,
            segment_bytes: segment_bytes.max(1),
            current: None,
            current_path: None,
            current_bytes: 0,
            seq,
            rotated_files: 0,
            bytes_written: 0,
            writes_skipped_for_headroom: 0,
        })
    }

    fn roll_segment(&mut self) -> io::Result<()> {
        self.seq += 1;
        let path = self.dir.join(format!("raw-{:06}.ndjson", self.seq));
        let f = OpenOptions::new().create(true).append(true).open(&path)?;
        self.current = Some(f);
        self.current_path = Some(path);
        self.current_bytes = 0;
        Ok(())
    }

    /// Append one raw line. Returns true if rotation deleted older capture files.
    pub fn append_line(&mut self, line: &str) -> io::Result<bool> {
        if self.current.is_none() || self.current_bytes >= self.segment_bytes {
            if self.current.is_some() {
                if let Some(f) = self.current.as_mut() {
                    f.flush()?;
                }
            }
            self.roll_segment()?;
        }
        let f = self.current.as_mut().unwrap();
        f.write_all(line.as_bytes())?;
        if !line.ends_with('\n') {
            f.write_all(b"\n")?;
        }
        let n = line.len() as u64 + 1;
        self.current_bytes += n;
        self.bytes_written += n;
        let report = self.rotate_if_needed()?;
        Ok(!report.deleted.is_empty())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(f) = self.current.as_mut() {
            f.flush()?;
        }
        Ok(())
    }

    pub fn total_bytes(&self) -> io::Result<u64> {
        Ok(list_captures(&self.dir)?.iter().map(|f| f.bytes).sum())
    }

    /// Delete oldest closed capture files until total size is within the limit.
    /// The active segment is kept. Only capture-named files in the captures dir are eligible.
    pub fn rotate_if_needed(&mut self) -> io::Result<RotationReport> {
        rotate_captures(&self.dir, self.limit_bytes, self.current_path.as_deref()).map(|mut r| {
            self.rotated_files += r.deleted.len() as u64;
            r.limit_bytes = self.limit_bytes;
            r
        })
    }
}

pub fn list_captures(dir: &Path) -> io::Result<Vec<CaptureFile>> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if !ft.is_file() {
            continue; // never follow symlinks or descend
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_capture_name(&name) {
            continue;
        }
        let md = entry.metadata()?;
        out.push(CaptureFile { path: entry.path(), bytes: md.len(), modified: md.modified().unwrap_or(std::time::UNIX_EPOCH) });
    }
    out.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

pub fn rotate_captures(dir: &Path, limit_bytes: u64, keep: Option<&Path>) -> io::Result<RotationReport> {
    let files = list_captures(dir)?;
    let before: u64 = files.iter().map(|f| f.bytes).sum();
    let mut total = before;
    let mut deleted = Vec::new();
    for f in &files {
        if total <= limit_bytes {
            break;
        }
        if keep.map(|k| k == f.path).unwrap_or(false) {
            continue;
        }
        // Defense in depth: re-check the name and parent right before deleting.
        let name = f.path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if f.path.parent() != Some(dir) || !is_capture_name(name) {
            continue;
        }
        fs::remove_file(&f.path)?;
        total = total.saturating_sub(f.bytes);
        deleted.push(name.to_string());
    }
    Ok(RotationReport { before_bytes: before, after_bytes: total, deleted, limit_bytes })
}

#[derive(Clone, Debug)]
pub struct QuotaStatus {
    pub reserved_bytes: u64,
    pub index_bytes: u64,
    pub capture_bytes: u64,
    pub capture_limit_bytes: u64,
    pub index_within_reserved: bool,
    pub free_bytes: Option<u64>,
    pub headroom_ok: bool,
}

/// Reserved metadata headroom check. The incident index is allowed to use up to
/// reserved_bytes. If free filesystem space drops below the unused reserved
/// headroom, capture writes should yield (rotate) rather than starve the index.
pub fn quota_status(store: &Store, captures: &CaptureRing, reserved_bytes: u64) -> QuotaStatus {
    let index_bytes = store.index_bytes();
    let capture_bytes = captures.total_bytes().unwrap_or(0);
    let free_bytes = fs_free_bytes(&store.root);
    let unused_reserved = reserved_bytes.saturating_sub(index_bytes);
    let headroom_ok = match free_bytes {
        Some(free) => free >= unused_reserved,
        None => true,
    };
    QuotaStatus {
        reserved_bytes,
        index_bytes,
        capture_bytes,
        capture_limit_bytes: captures.limit_bytes,
        index_within_reserved: index_bytes <= reserved_bytes,
        free_bytes,
        headroom_ok,
    }
}

/// Best-effort free space using statvfs. Returns None if unavailable.
pub fn fs_free_bytes(path: &Path) -> Option<u64> {
    #[repr(C)]
    struct Statvfs {
        f_bsize: usize,
        f_frsize: usize,
        f_blocks: u64,
        f_bfree: u64,
        f_bavail: u64,
        f_files: u64,
        f_ffree: u64,
        f_favail: u64,
        f_fsid: usize,
        f_flag: usize,
        f_namemax: usize,
        spare: [i32; 6],
    }
    extern "C" {
        fn statvfs(path: *const std::ffi::c_char, buf: *mut Statvfs) -> i32;
    }
    let c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut buf = Statvfs {
        f_bsize: 0,
        f_frsize: 0,
        f_blocks: 0,
        f_bfree: 0,
        f_bavail: 0,
        f_files: 0,
        f_ffree: 0,
        f_favail: 0,
        f_fsid: 0,
        f_flag: 0,
        f_namemax: 0,
        spare: [0; 6],
    };
    let rc = unsafe { statvfs(c.as_ptr(), &mut buf) };
    if rc != 0 {
        return None;
    }
    let unit = if buf.f_frsize > 0 { buf.f_frsize as u64 } else { buf.f_bsize as u64 };
    Some(buf.f_bavail.saturating_mul(unit))
}
