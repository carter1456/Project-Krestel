//! Thin, safe-ish wrapper over the system SQLite C library (no external crates).
//!
//! Only the handful of calls kresteld needs: open, exec, prepared statements with
//! bound parameters, and row reading. All SQL values go through bound parameters,
//! so untrusted radio text is never interpolated into SQL.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fmt;
use std::path::Path;

#[repr(C)]
struct sqlite3 {
    _private: [u8; 0],
}
#[repr(C)]
struct sqlite3_stmt {
    _private: [u8; 0],
}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
const SQLITE_OPEN_FULLMUTEX: c_int = 0x0001_0000;
/// SQLITE_TRANSIENT: tell SQLite to copy bound text/blob immediately.
const SQLITE_TRANSIENT: isize = -1;

extern "C" {
    fn sqlite3_libversion() -> *const c_char;
    fn sqlite3_open_v2(filename: *const c_char, pp_db: *mut *mut sqlite3, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut sqlite3) -> c_int;
    fn sqlite3_errmsg(db: *mut sqlite3) -> *const c_char;
    fn sqlite3_exec(
        db: *mut sqlite3,
        sql: *const c_char,
        cb: Option<extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int>,
        arg: *mut c_void,
        errmsg: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_free(p: *mut c_void);
    fn sqlite3_prepare_v2(db: *mut sqlite3, sql: *const c_char, n: c_int, stmt: *mut *mut sqlite3_stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_finalize(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_step(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_reset(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_clear_bindings(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut sqlite3_stmt, idx: c_int, v: i64) -> c_int;
    fn sqlite3_bind_double(stmt: *mut sqlite3_stmt, idx: c_int, v: f64) -> c_int;
    fn sqlite3_bind_null(stmt: *mut sqlite3_stmt, idx: c_int) -> c_int;
    fn sqlite3_bind_text(stmt: *mut sqlite3_stmt, idx: c_int, v: *const c_char, n: c_int, destructor: isize) -> c_int;
    fn sqlite3_column_count(stmt: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_column_type(stmt: *mut sqlite3_stmt, col: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut sqlite3_stmt, col: c_int) -> i64;
    fn sqlite3_column_double(stmt: *mut sqlite3_stmt, col: c_int) -> f64;
    fn sqlite3_column_text(stmt: *mut sqlite3_stmt, col: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut sqlite3_stmt, col: c_int) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut sqlite3) -> i64;
    fn sqlite3_changes(db: *mut sqlite3) -> c_int;
    fn sqlite3_busy_timeout(db: *mut sqlite3, ms: c_int) -> c_int;
}

pub fn libversion() -> String {
    unsafe { CStr::from_ptr(sqlite3_libversion()).to_string_lossy().into_owned() }
}

#[derive(Debug, Clone)]
pub struct SqlError {
    pub message: String,
}

impl fmt::Display for SqlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sqlite: {}", self.message)
    }
}
impl std::error::Error for SqlError {}

pub type SqlResult<T> = Result<T, SqlError>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
}

impl Value {
    pub fn opt_text(s: Option<&str>) -> Value {
        match s {
            Some(s) => Value::Text(s.to_string()),
            None => Value::Null,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Real(r) => Some(*r as i64),
            Value::Text(t) => t.parse().ok(),
            Value::Null => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }
}

pub struct Db {
    raw: *mut sqlite3,
}

// The connection is opened FULLMUTEX (serialized mode); kresteld uses it from one thread.
unsafe impl Send for Db {}

impl Db {
    pub fn open(path: &Path) -> SqlResult<Db> {
        let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| SqlError { message: "path contains NUL".into() })?;
        let mut raw: *mut sqlite3 = std::ptr::null_mut();
        let rc = unsafe {
            sqlite3_open_v2(
                cpath.as_ptr(),
                &mut raw,
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX,
                std::ptr::null(),
            )
        };
        if rc != SQLITE_OK {
            let msg = if raw.is_null() {
                format!("open failed (code {})", rc)
            } else {
                unsafe { CStr::from_ptr(sqlite3_errmsg(raw)).to_string_lossy().into_owned() }
            };
            if !raw.is_null() {
                unsafe { sqlite3_close_v2(raw) };
            }
            return Err(SqlError { message: msg });
        }
        unsafe { sqlite3_busy_timeout(raw, 5000) };
        Ok(Db { raw })
    }

    fn errmsg(&self) -> String {
        unsafe { CStr::from_ptr(sqlite3_errmsg(self.raw)).to_string_lossy().into_owned() }
    }

    pub fn exec(&self, sql: &str) -> SqlResult<()> {
        let csql = CString::new(sql).map_err(|_| SqlError { message: "sql contains NUL".into() })?;
        let mut err: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { sqlite3_exec(self.raw, csql.as_ptr(), None, std::ptr::null_mut(), &mut err) };
        if rc != SQLITE_OK {
            let msg = if !err.is_null() {
                let m = unsafe { CStr::from_ptr(err).to_string_lossy().into_owned() };
                unsafe { sqlite3_free(err as *mut c_void) };
                m
            } else {
                self.errmsg()
            };
            return Err(SqlError { message: msg });
        }
        Ok(())
    }

    pub fn prepare(&self, sql: &str) -> SqlResult<Stmt<'_>> {
        let csql = CString::new(sql).map_err(|_| SqlError { message: "sql contains NUL".into() })?;
        let mut st: *mut sqlite3_stmt = std::ptr::null_mut();
        let rc = unsafe { sqlite3_prepare_v2(self.raw, csql.as_ptr(), -1, &mut st, std::ptr::null_mut()) };
        if rc != SQLITE_OK || st.is_null() {
            return Err(SqlError { message: format!("{} (in: {})", self.errmsg(), sql) });
        }
        Ok(Stmt { db: self, raw: st })
    }

    /// Run a statement that returns no rows. Returns rows changed.
    pub fn execute(&self, sql: &str, params: &[Value]) -> SqlResult<usize> {
        let mut st = self.prepare(sql)?;
        st.bind_all(params)?;
        loop {
            match st.step_raw()? {
                Step::Row => continue,
                Step::Done => break,
            }
        }
        Ok(unsafe { sqlite3_changes(self.raw) } as usize)
    }

    pub fn query(&self, sql: &str, params: &[Value]) -> SqlResult<Vec<Vec<Value>>> {
        let mut st = self.prepare(sql)?;
        st.bind_all(params)?;
        let mut rows = Vec::new();
        while let Step::Row = st.step_raw()? {
            rows.push(st.row());
        }
        Ok(rows)
    }

    pub fn query_i64(&self, sql: &str, params: &[Value]) -> SqlResult<i64> {
        let rows = self.query(sql, params)?;
        Ok(rows.first().and_then(|r| r.first()).and_then(|v| v.as_i64()).unwrap_or(0))
    }

    pub fn query_string(&self, sql: &str) -> SqlResult<String> {
        let rows = self.query(sql, &[])?;
        Ok(rows
            .first()
            .and_then(|r| r.first())
            .map(|v| match v {
                Value::Text(t) => t.clone(),
                Value::Int(i) => i.to_string(),
                Value::Real(r) => r.to_string(),
                Value::Null => String::new(),
            })
            .unwrap_or_default())
    }

    pub fn last_insert_rowid(&self) -> i64 {
        unsafe { sqlite3_last_insert_rowid(self.raw) }
    }

    pub fn begin(&self) -> SqlResult<()> {
        self.exec("BEGIN IMMEDIATE")
    }
    pub fn commit(&self) -> SqlResult<()> {
        self.exec("COMMIT")
    }
    pub fn rollback(&self) {
        let _ = self.exec("ROLLBACK");
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { sqlite3_close_v2(self.raw) };
    }
}

enum Step {
    Row,
    Done,
}

pub struct Stmt<'a> {
    db: &'a Db,
    raw: *mut sqlite3_stmt,
}

impl<'a> Stmt<'a> {
    fn bind_all(&mut self, params: &[Value]) -> SqlResult<()> {
        unsafe {
            sqlite3_reset(self.raw);
            sqlite3_clear_bindings(self.raw);
        }
        for (i, p) in params.iter().enumerate() {
            let idx = (i + 1) as c_int;
            let rc = match p {
                Value::Null => unsafe { sqlite3_bind_null(self.raw, idx) },
                Value::Int(v) => unsafe { sqlite3_bind_int64(self.raw, idx, *v) },
                Value::Real(v) => unsafe { sqlite3_bind_double(self.raw, idx, *v) },
                Value::Text(s) => unsafe {
                    sqlite3_bind_text(self.raw, idx, s.as_ptr() as *const c_char, s.len() as c_int, SQLITE_TRANSIENT)
                },
            };
            if rc != SQLITE_OK {
                return Err(SqlError { message: self.db.errmsg() });
            }
        }
        Ok(())
    }

    fn step_raw(&mut self) -> SqlResult<Step> {
        let rc = unsafe { sqlite3_step(self.raw) };
        match rc {
            SQLITE_ROW => Ok(Step::Row),
            SQLITE_DONE => Ok(Step::Done),
            _ => Err(SqlError { message: self.db.errmsg() }),
        }
    }

    fn row(&self) -> Vec<Value> {
        let n = unsafe { sqlite3_column_count(self.raw) };
        let mut out = Vec::with_capacity(n as usize);
        for c in 0..n {
            let t = unsafe { sqlite3_column_type(self.raw, c) };
            out.push(match t {
                1 => Value::Int(unsafe { sqlite3_column_int64(self.raw, c) }),
                2 => Value::Real(unsafe { sqlite3_column_double(self.raw, c) }),
                3 => {
                    let p = unsafe { sqlite3_column_text(self.raw, c) };
                    let len = unsafe { sqlite3_column_bytes(self.raw, c) } as usize;
                    if p.is_null() {
                        Value::Null
                    } else {
                        let bytes = unsafe { std::slice::from_raw_parts(p, len) };
                        Value::Text(String::from_utf8_lossy(bytes).into_owned())
                    }
                }
                _ => Value::Null,
            });
        }
        out
    }
}

impl<'a> Drop for Stmt<'a> {
    fn drop(&mut self) {
        unsafe { sqlite3_finalize(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wal_and_foreign_keys_and_binding() {
        let dir = std::env::temp_dir().join(format!("kresteld-sqlite-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db = Db::open(&dir.join("t.sqlite")).unwrap();
        db.exec("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; CREATE TABLE a(id INTEGER PRIMARY KEY, s TEXT);").unwrap();
        assert_eq!(db.query_string("PRAGMA journal_mode").unwrap().to_lowercase(), "wal");
        assert_eq!(db.query_i64("PRAGMA foreign_keys", &[]).unwrap(), 1);
        let hostile = "'); DROP TABLE a; -- <b>\"\n";
        db.execute("INSERT INTO a(s) VALUES (?1)", &[Value::Text(hostile.into())]).unwrap();
        let rows = db.query("SELECT s FROM a", &[]).unwrap();
        assert_eq!(rows[0][0].as_str(), Some(hostile));
        assert!(libversion().starts_with('3'));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
