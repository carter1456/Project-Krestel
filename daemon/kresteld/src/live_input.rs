//! Read-only live input: NDJSON lines from a serial TTY, USB CDC device, PTY, or FIFO.
//!
//! The input is opened with O_RDONLY (plus O_NONBLOCK and O_NOCTTY). kresteld never
//! writes to the sensor device and never sends it commands. Bytes are only read.
//!
//! Behavior:
//! * Missing device: retried until it appears; one "input_waiting" status record.
//! * Disconnect (EOF on a TTY/PTY, hang-up, read error, or a FIFO whose writer closed):
//!   a "gap" record (input_disconnected) is stored, any partial line without a
//!   trailing newline is dropped and counted, and the device is reopened.
//! * Reconnect: a "status" record (input_reconnected) is stored.
//! * Partial lines are held until the newline arrives; lines over the size limit are
//!   discarded up to the next newline.
//!
//! Serial line settings (baud rate, raw mode) are not changed here. Use
//! `stty -F /dev/ttyACM0 115200 raw -echo` before starting, as documented in
//! scripts/orbic/README.md. USB CDC ignores the baud rate anyway.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
}

const POLLIN: i16 = 0x001;
const POLLERR: i16 = 0x008;
const POLLHUP: i16 = 0x010;

#[derive(Clone, Debug)]
pub struct LiveOptions {
    pub path: String,
    pub max_line_bytes: usize,
    pub retry_ms: u64,
    /// Stop after this many milliseconds (0 = run until signal/kill).
    pub run_ms: u64,
    /// Stop after the first disconnect once at least one line was read (one-shot FIFO runs).
    pub exit_on_disconnect: bool,
}

#[derive(Default, Debug, Clone)]
pub struct LiveStats {
    pub bytes_read: u64,
    pub lines: u64,
    pub connects: u64,
    pub disconnects: u64,
    pub partial_lines_dropped: u64,
    pub oversize_lines: u64,
    pub open_failures: u64,
}

pub enum LinkEvent {
    Waiting(String),
    Connected,
    Reconnected,
    Disconnected(String),
    PartialDropped(usize),
}

/// Split a byte stream into complete lines, keeping partial lines between reads.
pub struct LineSplitter {
    buf: Vec<u8>,
    dropping_oversize: bool,
    max_line: usize,
}

impl LineSplitter {
    pub fn new(max_line: usize) -> Self {
        LineSplitter { buf: Vec::new(), dropping_oversize: false, max_line: max_line.max(1) }
    }
    pub fn pending_bytes(&self) -> usize {
        self.buf.len()
    }
    /// Feed bytes; returns complete lines (lossy UTF-8, trailing \r removed) and oversize count.
    pub fn push(&mut self, data: &[u8]) -> (Vec<String>, u64) {
        let mut out = Vec::new();
        let mut oversize = 0;
        for &b in data {
            if b == b'\n' {
                if self.dropping_oversize {
                    self.dropping_oversize = false;
                    oversize += 1;
                    out.push(" ".repeat(self.max_line + 1) + "{\"oversize\":true}");
                } else {
                    if self.buf.last() == Some(&b'\r') {
                        self.buf.pop();
                    }
                    out.push(String::from_utf8_lossy(&self.buf).into_owned());
                }
                self.buf.clear();
                continue;
            }
            if self.dropping_oversize {
                continue;
            }
            if self.buf.len() >= self.max_line {
                self.dropping_oversize = true;
                self.buf.clear();
                continue;
            }
            self.buf.push(b);
        }
        (out, oversize)
    }
    /// Drop any buffered partial line. Returns how many bytes were dropped.
    pub fn drop_partial(&mut self) -> usize {
        let n = self.buf.len();
        self.buf.clear();
        self.dropping_oversize = false;
        n
    }
}

fn open_read_only(path: &str) -> io::Result<std::fs::File> {
    OpenOptions::new()
        .read(true)
        .write(false)
        .custom_flags(O_NONBLOCK | O_NOCTTY)
        .open(path)
}

fn is_fifo(path: &str) -> bool {
    std::fs::metadata(path).map(|m| m.file_type().is_fifo()).unwrap_or(false)
}

/// Run the read loop. `on_line` receives each complete line; `on_link` receives link events.
/// `tick` is called regularly (about every 200 ms) so the caller can publish data.
pub fn run_live<L, K, T>(
    opts: &LiveOptions,
    stop: Arc<AtomicBool>,
    mut on_line: L,
    mut on_link: K,
    mut tick: T,
) -> io::Result<LiveStats>
where
    L: FnMut(&str) -> io::Result<()>,
    K: FnMut(LinkEvent) -> io::Result<()>,
    T: FnMut(&LiveStats) -> io::Result<()>,
{
    let mut stats = LiveStats::default();
    let started = Instant::now();
    let mut splitter = LineSplitter::new(opts.max_line_bytes);
    let mut ever_connected = false;
    let mut waiting_reported = false;
    let mut file: Option<std::fs::File> = None;
    let mut fifo_writer_seen = false;
    let mut buf = [0u8; 8192];
    let mut last_tick = Instant::now();

    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        if opts.run_ms > 0 && started.elapsed() >= Duration::from_millis(opts.run_ms) {
            break;
        }
        if file.is_none() {
            match open_read_only(&opts.path) {
                Ok(f) => {
                    stats.connects += 1;
                    fifo_writer_seen = false;
                    if ever_connected {
                        on_link(LinkEvent::Reconnected)?;
                    } else {
                        on_link(LinkEvent::Connected)?;
                    }
                    ever_connected = true;
                    file = Some(f);
                }
                Err(e) => {
                    stats.open_failures += 1;
                    if !waiting_reported {
                        waiting_reported = true;
                        on_link(LinkEvent::Waiting(format!("{}: {}", opts.path, e)))?;
                    }
                    tick(&stats)?;
                    std::thread::sleep(Duration::from_millis(opts.retry_ms.max(50)));
                    continue;
                }
            }
        }

        let f = file.as_mut().unwrap();
        let fifo = is_fifo(&opts.path);
        let mut pfd = PollFd { fd: f.as_raw_fd(), events: POLLIN, revents: 0 };
        let pr = unsafe { poll(&mut pfd as *mut PollFd, 1, 200) };
        let mut disconnected: Option<String> = None;
        if pr > 0 {
            if fifo && (pfd.revents & POLLHUP) != 0 && (pfd.revents & POLLIN) == 0 {
                // Writer closed (or never attached). If a writer was seen, this is a disconnect.
                if fifo_writer_seen {
                    disconnected = Some("FIFO writer closed".into());
                }
            } else {
                match f.read(&mut buf) {
                    Ok(0) => {
                        if fifo {
                            if fifo_writer_seen {
                                disconnected = Some("FIFO writer closed".into());
                            }
                        } else {
                            disconnected = Some("end of stream".into());
                        }
                    }
                    Ok(n) => {
                        fifo_writer_seen = true;
                        stats.bytes_read += n as u64;
                        let (lines, oversize) = splitter.push(&buf[..n]);
                        stats.oversize_lines += oversize;
                        for l in lines {
                            stats.lines += 1;
                            on_line(&l)?;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        fifo_writer_seen = fifo_writer_seen || !fifo;
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        disconnected = Some(format!("read error: {}", e));
                    }
                }
            }
            if fifo && (pfd.revents & (POLLERR | POLLHUP)) != 0 && disconnected.is_none() && fifo_writer_seen && (pfd.revents & POLLIN) == 0 {
                disconnected = Some("FIFO writer closed".into());
            }
        } else if pr == 0 && fifo && fifo_writer_seen {
            // Poll timeout: check hang-up state explicitly.
            let mut p2 = PollFd { fd: f.as_raw_fd(), events: POLLIN, revents: 0 };
            let _ = unsafe { poll(&mut p2 as *mut PollFd, 1, 0) };
            if p2.revents & POLLHUP != 0 {
                // Drain remaining bytes first.
                loop {
                    match f.read(&mut buf) {
                        Ok(n) if n > 0 => {
                            stats.bytes_read += n as u64;
                            let (lines, oversize) = splitter.push(&buf[..n]);
                            stats.oversize_lines += oversize;
                            for l in lines {
                                stats.lines += 1;
                                on_line(&l)?;
                            }
                        }
                        _ => break,
                    }
                }
                disconnected = Some("FIFO writer closed".into());
            }
        }

        if let Some(why) = disconnected {
            stats.disconnects += 1;
            let dropped = splitter.drop_partial();
            if dropped > 0 {
                stats.partial_lines_dropped += 1;
                on_link(LinkEvent::PartialDropped(dropped))?;
            }
            on_link(LinkEvent::Disconnected(why))?;
            file = None;
            tick(&stats)?;
            if opts.exit_on_disconnect {
                break;
            }
            std::thread::sleep(Duration::from_millis(opts.retry_ms.max(50)));
            continue;
        }

        if last_tick.elapsed() >= Duration::from_millis(200) {
            last_tick = Instant::now();
            tick(&stats)?;
        }
    }
    let dropped = splitter.drop_partial();
    if dropped > 0 {
        stats.partial_lines_dropped += 1;
        on_link(LinkEvent::PartialDropped(dropped))?;
    }
    tick(&stats)?;
    let _ = Path::new(&opts.path);
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitter_holds_partial_lines_until_newline() {
        let mut s = LineSplitter::new(1024);
        let (l, _) = s.push(b"{\"a\":1}\n{\"b\"");
        assert_eq!(l, vec!["{\"a\":1}".to_string()]);
        assert_eq!(s.pending_bytes(), 4);
        let (l, _) = s.push(b":2}\r\n");
        assert_eq!(l, vec!["{\"b\":2}".to_string()]);
        assert_eq!(s.pending_bytes(), 0);
        s.push(b"partial");
        assert_eq!(s.drop_partial(), 7);
        assert_eq!(s.pending_bytes(), 0);
    }

    #[test]
    fn splitter_discards_oversize_until_newline() {
        let mut s = LineSplitter::new(8);
        let (l, over) = s.push(b"0123456789abcdef\nok\n");
        assert_eq!(over, 1);
        assert_eq!(l.len(), 2);
        assert_eq!(l[1], "ok");
    }
}
