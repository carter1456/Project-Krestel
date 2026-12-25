//! kresteld command line.
//!
//!   kresteld replay --input FILE --data-dir DIR [options]
//!   kresteld stdin --data-dir DIR [options]
//!   kresteld serve --data-dir DIR [--bind 127.0.0.1:8080]
//!   kresteld rotate --data-dir DIR --limit-bytes N
//!   kresteld mark-expected --data-dir DIR --observation ID [--note TEXT] [--at WALL]
//!
//! Options for replay/stdin:
//!   --window-ms N              correlation window (default 15000)
//!   --profile quiet_travel|balanced|aggressive_field
//!   --stealth                  screen dark, haptic only
//!   --quiet-hours START-END    minutes from midnight, e.g. 1320-420
//!   --local-minute N           minute of day used for quiet hours during replay
//!   --phone-notifications      include optional local phone payloads (off by default)
//!   --capture-limit-bytes N    raw capture ring limit
//!   --capture-segment-bytes N
//!   --reserved-bytes N         reserved metadata headroom
//!   --max-line-bytes N

use kresteld::alerts::Profile;
use kresteld::pipeline::{Pipeline, PipelineConfig};
use kresteld::storage::{rotate_captures, Store};
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> &'static str {
    "kresteld — Project Krestel passive host daemon\n\
     usage:\n\
       kresteld replay --input FILE --data-dir DIR [options]\n\
       kresteld stdin --data-dir DIR [options]\n\
       kresteld serve --data-dir DIR [--bind 127.0.0.1:8080] [--web-dir DIR|--no-web]\n\
       kresteld live --input PATH --data-dir DIR [--bind 127.0.0.1:8787] [--web-dir DIR] [options]\n\
       kresteld live --input-serial PATH ...   (same as --input; serial TTY, PTY, or FIFO)\n\
       kresteld rotate --data-dir DIR --limit-bytes N\n\
       kresteld mark-expected --data-dir DIR --observation ID [--note TEXT] [--at WALL]\n"
}

struct Args {
    cmd: String,
    map: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.map.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
    fn u64(&self, k: &str, default: u64) -> u64 {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(default)
    }
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or_else(|| "missing command".to_string())?;
    let mut map = Vec::new();
    let mut flags = Vec::new();
    while let Some(a) = it.next() {
        if let Some(key) = a.strip_prefix("--") {
            if matches!(key, "stealth" | "phone-notifications" | "verbose" | "exit-on-disconnect" | "no-web") {
                flags.push(key.to_string());
            } else {
                let v = it.next().ok_or_else(|| format!("--{} needs a value", key))?;
                map.push((key.to_string(), v));
            }
        } else {
            return Err(format!("unexpected argument {}", a));
        }
    }
    Ok(Args { cmd, map, flags })
}

fn config_from(args: &Args) -> Result<PipelineConfig, String> {
    let mut cfg = PipelineConfig::default();
    cfg.window_ms = args.u64("window-ms", cfg.window_ms);
    cfg.capture_limit_bytes = args.u64("capture-limit-bytes", cfg.capture_limit_bytes);
    cfg.capture_segment_bytes = args.u64("capture-segment-bytes", cfg.capture_segment_bytes);
    cfg.reserved_metadata_bytes = args.u64("reserved-bytes", cfg.reserved_metadata_bytes);
    cfg.max_line_bytes = args.u64("max-line-bytes", cfg.max_line_bytes as u64) as usize;
    cfg.local_minute = args.u64("local-minute", cfg.local_minute as u64) as u16;
    if let Some(p) = args.get("profile") {
        cfg.alerts.profile = Profile::parse(p).ok_or_else(|| format!("unknown profile {}", p))?;
    }
    cfg.alerts.stealth = args.flag("stealth");
    cfg.alerts.phone_notifications = args.flag("phone-notifications");
    cfg.alerts.cooldown_ms = args.u64("cooldown-ms", cfg.alerts.cooldown_ms);
    if let Some(q) = args.get("quiet-hours") {
        let (a, b) = q.split_once('-').ok_or_else(|| "quiet-hours must be START-END minutes".to_string())?;
        let start: u16 = a.parse().map_err(|_| "bad quiet-hours start".to_string())?;
        let end: u16 = b.parse().map_err(|_| "bad quiet-hours end".to_string())?;
        cfg.alerts.quiet_hours = Some((start, end));
    }
    Ok(cfg)
}


/// Pick the dashboard directory: --web-dir, else ./web, ../web, ../../web if present.
fn resolve_web_dir(args: &Args) -> Option<PathBuf> {
    if args.flag("no-web") {
        return None;
    }
    if let Some(d) = args.get("web-dir") {
        let p = PathBuf::from(d);
        if p.join("index.html").is_file() {
            return Some(p);
        }
        eprintln!("kresteld: --web-dir {} has no index.html; serving the API only", d);
        return None;
    }
    for c in ["web", "../web", "../../web"] {
        let p = PathBuf::from(c);
        if p.join("index.html").is_file() {
            return Some(p);
        }
    }
    None
}

fn iso_utc(secs: u64) -> String {
    // Civil date from Unix seconds (Howard Hinnant's algorithm), UTC.
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    match args.cmd.as_str() {
        "replay" | "stdin" => {
            let data_dir = PathBuf::from(args.get("data-dir").unwrap_or("krestel-data"));
            let cfg = config_from(&args)?;
            let mut p = Pipeline::open(&data_dir, cfg).map_err(|e| e.to_string())?;
            if args.cmd == "replay" {
                let input = args.get("input").ok_or_else(|| "replay needs --input FILE".to_string())?;
                let f = File::open(input).map_err(|e| format!("{}: {}", input, e))?;
                p.ingest_reader(BufReader::new(f)).map_err(|e| e.to_string())?;
            } else {
                let stdin = io::stdin();
                p.ingest_reader(BufReader::new(stdin.lock())).map_err(|e| e.to_string())?;
            }
            let stdout = io::stdout();
            let mut out = stdout.lock();
            use std::io::Write;
            if args.flag("verbose") {
                for line in p.take_printed() {
                    let _ = writeln!(out, "{}", line);
                }
            }
            p.write_summary(&mut out).map_err(|e| e.to_string())?;
            Ok(())
        }
        "serve" => {
            let data_dir = PathBuf::from(args.get("data-dir").unwrap_or("krestel-data"));
            let bind = args.get("bind").unwrap_or("127.0.0.1:8080");
            let opts = kresteld::http_api::ServeOptions { web_dir: resolve_web_dir(&args) };
            kresteld::http_api::serve_with(&data_dir, bind, opts).map_err(|e| e.to_string())
        }
        "live" => {
            let data_dir = PathBuf::from(args.get("data-dir").unwrap_or("krestel-data"));
            let input = args
                .get("input")
                .or_else(|| args.get("input-serial"))
                .ok_or_else(|| "live needs --input PATH (serial TTY, PTY, or FIFO)".to_string())?
                .to_string();
            let bind = args.get("bind").unwrap_or("127.0.0.1:8787").to_string();
            let cfg = config_from(&args)?;
            let mut p = Pipeline::open(&data_dir, cfg.clone()).map_err(|e| e.to_string())?;
            p.begin_live().map_err(|e| e.to_string())?;
            let p = std::cell::RefCell::new(p);
            p.borrow_mut().set_live_meta("live_input_mode", "read_only").map_err(|e| e.to_string())?;
            p.borrow_mut().set_live_meta("live_input_path", &input).map_err(|e| e.to_string())?;
            p.borrow_mut().set_live_meta("live_input_state", "starting").map_err(|e| e.to_string())?;

            let opts = kresteld::http_api::ServeOptions { web_dir: resolve_web_dir(&args) };
            let http_dir = data_dir.clone();
            let http_bind = bind.clone();
            std::thread::spawn(move || {
                if let Err(e) = kresteld::http_api::serve_with(&http_dir, &http_bind, opts) {
                    eprintln!("kresteld: http server stopped: {}", e);
                }
            });

            let started = std::time::Instant::now();
            let wall = || -> Option<String> {
                let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
                Some(iso_utc(d.as_secs()))
            };
            let live_opts = kresteld::live_input::LiveOptions {
                path: input.clone(),
                max_line_bytes: cfg.max_line_bytes,
                retry_ms: args.u64("retry-ms", 1000),
                run_ms: args.u64("run-ms", 0),
                exit_on_disconnect: args.flag("exit-on-disconnect"),
            };
            let verbose = args.flag("verbose");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let input_for_links = input.clone();
            let stats = kresteld::live_input::run_live(
                &live_opts,
                stop,
                |line| {
                    p.borrow_mut().ingest_live_line(line)?;
                    if verbose {
                        for l in p.borrow_mut().take_printed() {
                            println!("{}", l);
                        }
                    } else {
                        p.borrow_mut().take_printed();
                    }
                    Ok(())
                },
                |ev| {
                    use kresteld::live_input::LinkEvent;
                    let mono = started.elapsed().as_millis() as u64;
                    let w = wall();
                    match ev {
                        LinkEvent::Waiting(why) => {
                            eprintln!("kresteld: waiting for input ({})", why);
                            p.borrow_mut().set_live_meta("live_input_state", "waiting")?;
                            p.borrow_mut().record_link_event("status", "input_waiting", mono, w.as_deref(), &input_for_links, "input not available yet; kresteld keeps retrying and never writes to the sensor")?;
                        }
                        LinkEvent::Connected => {
                            eprintln!("kresteld: input connected (read-only): {}", input_for_links);
                            p.borrow_mut().set_live_meta("live_input_state", "connected")?;
                            p.borrow_mut().record_link_event("status", "input_connected", mono, w.as_deref(), &input_for_links, "read-only input opened")?;
                        }
                        LinkEvent::Reconnected => {
                            eprintln!("kresteld: input reconnected (read-only): {}", input_for_links);
                            p.borrow_mut().set_live_meta("live_input_state", "connected")?;
                            p.borrow_mut().record_link_event("status", "input_reconnected", mono, w.as_deref(), &input_for_links, "read-only input reopened after a disconnect")?;
                        }
                        LinkEvent::Disconnected(why) => {
                            eprintln!("kresteld: input disconnected: {}", why);
                            p.borrow_mut().set_live_meta("live_input_state", "disconnected")?;
                            p.borrow_mut().record_link_event("gap", "input_disconnected", mono, w.as_deref(), &input_for_links, &format!("input link lost ({}); events during this gap were not observed", why))?;
                        }
                        LinkEvent::PartialDropped(n) => {
                            p.borrow_mut().record_link_event("gap", "partial_line_dropped", mono, w.as_deref(), &input_for_links, &format!("{} bytes of an incomplete line were dropped at disconnect", n))?;
                        }
                    }
                    Ok(())
                },
                |st| {
                    p.borrow_mut().set_live_meta("live_input_connects", &st.connects.to_string())?;
                    p.borrow_mut().set_live_meta("live_input_disconnects", &st.disconnects.to_string())?;
                    p.borrow_mut().set_live_meta("live_partial_lines_dropped", &st.partial_lines_dropped.to_string())?;
                    p.borrow_mut().publish_live()
                },
            )
            .map_err(|e| e.to_string())?;
            p.borrow_mut().finish_live().map_err(|e| e.to_string())?;
            println!("live_bytes_read: {}", stats.bytes_read);
            println!("live_lines: {}", stats.lines);
            println!("live_connects: {}", stats.connects);
            println!("live_disconnects: {}", stats.disconnects);
            println!("live_partial_lines_dropped: {}", stats.partial_lines_dropped);
            let stdout = io::stdout();
            let mut out = stdout.lock();
            p.borrow().write_summary(&mut out).map_err(|e| e.to_string())?;
            Ok(())
        }
        "rotate" => {
            let data_dir = PathBuf::from(args.get("data-dir").unwrap_or("krestel-data"));
            let limit = args.u64("limit-bytes", 64 * 1024 * 1024);
            let store = Store::open(&data_dir).map_err(|e| e.to_string())?;
            let before_obs = store.count("observations");
            let before_inc = store.count("incidents");
            let before_base = store.count("baseline_history");
            let report = rotate_captures(&data_dir.join("captures"), limit, None).map_err(|e| e.to_string())?;
            println!("capture_bytes_before: {}", report.before_bytes);
            println!("capture_bytes_after: {}", report.after_bytes);
            println!("capture_files_deleted: {}", report.deleted.len());
            for d in &report.deleted {
                println!("deleted: {}", d);
            }
            println!("observations_before: {}", before_obs);
            println!("observations_after: {}", store.count("observations"));
            println!("incidents_before: {}", before_inc);
            println!("incidents_after: {}", store.count("incidents"));
            println!("baseline_history_before: {}", before_base);
            println!("baseline_history_after: {}", store.count("baseline_history"));
            println!("index_bytes: {}", store.index_bytes());
            let _ = Path::new("");
            Ok(())
        }
        "mark-expected" => {
            let data_dir = PathBuf::from(args.get("data-dir").unwrap_or("krestel-data"));
            let id: i64 = args.get("observation").and_then(|s| s.parse().ok()).ok_or_else(|| "need --observation ID".to_string())?;
            let note = args.get("note").unwrap_or("");
            let at = args.get("at").unwrap_or("1970-01-01T00:00:00Z");
            let mut store = Store::open(&data_dir).map_err(|e| e.to_string())?;
            let hid = store.mark_expected(id, at, note).map_err(|e| e.to_string())?;
            println!("baseline_history_id: {}", hid);
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown command {}\n{}", other, usage())),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kresteld: {}", e);
            ExitCode::FAILURE
        }
    }
}
