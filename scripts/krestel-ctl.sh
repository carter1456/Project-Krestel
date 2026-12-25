#!/usr/bin/env bash
# Project Krestel — shell control for a running kresteld (read-only API).
#
# Usage:
#   scripts/krestel-ctl.sh health
#   scripts/krestel-ctl.sh incidents
#   scripts/krestel-ctl.sh observations [since-id]
#   scripts/krestel-ctl.sh coverage
#   scripts/krestel-ctl.sh tail [--seconds N] [--since ID]   # live SSE as NDJSON
#   scripts/krestel-ctl.sh export <inc-id|obs-id> [out.json]
#   scripts/krestel-ctl.sh locks
#
# Environment:
#   KRESTELD_URL   base URL (default http://127.0.0.1:8787)
#   RAW=1          print raw JSON instead of the short summary
#
# Only GET requests are sent. kresteld rejects every other method with 405.

set -u

TAIL_PY='
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
for line in sys.stdin:
    line = line.rstrip("\n")
    if line.startswith("data: "):
        raw = line[6:]
        try:
            d = json.loads(raw)
        except ValueError:
            continue
        if "event_type" in d:
            print(json.dumps({"id": d.get("id"), "sensor_id": d.get("sensor_id"), "event_kind": d.get("event_kind"), "event_type": d.get("event_type"), "urgency": d.get("urgency"), "confidence": d.get("confidence"), "headline": d.get("headline")}, separators=(",", ":")), flush=True)
'
BASE="${KRESTELD_URL:-http://127.0.0.1:8787}"
cmd="${1:-help}"
shift || true

need_curl() {
  command -v curl >/dev/null 2>&1 || { echo "krestel-ctl: curl is required" >&2; exit 2; }
}

get() {
  need_curl
  local out
  if ! out="$(curl -fsS --max-time 10 "$BASE$1" 2>&1)"; then
    echo "krestel-ctl: cannot GET $BASE$1 ($out)" >&2
    echo "krestel-ctl: is kresteld running? Try scripts/run-bench.sh" >&2
    exit 1
  fi
  printf '%s\n' "$out"
}

pretty() {
  if [ "${RAW:-0}" = "1" ] || ! command -v python3 >/dev/null 2>&1; then
    cat
  else
    python3 -c "$1"
  fi
}

case "$cmd" in
  health)
    get /api/v1/health | pretty '
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
d = json.load(sys.stdin)
print("status:        %s" % d.get("status"))
print("receive_only:  %s" % d.get("receive_only"))
print("read_only_api: %s" % d.get("read_only_api"))
print("input_state:   %s" % d.get("input_state"))
print("observations:  %s" % d.get("observations"))
print("incidents:     %s" % d.get("incidents"))
print("quarantine:    %s" % d.get("quarantine"))
print("parse_errors:  %s" % d.get("parse_errors"))
for s in d.get("sensors", []):
    print("sensor:        %-12s radio=%-8s events=%-5s lock=%s" % (s.get("sensor_id"), s.get("radio"), s.get("events"), s.get("lock_state")))
st = d.get("storage", {})
print("index_bytes:   %s   capture_bytes: %s" % (st.get("incident_index_used_bytes"), st.get("capture_ring_used_bytes")))
'
    ;;
  incidents)
    get /api/v1/incidents | pretty '
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
d = json.load(sys.stdin)
rows = d.get("incidents", [])
print("%d incident(s)" % len(rows))
for i in rows:
    print("%-8s %-7s %-9s %-10s %s" % (i.get("id"), i.get("urgency"), i.get("confidence"), i.get("radio"), i.get("headline")))
'
    ;;
  observations)
    since="${1:-0}"
    get "/api/v1/observations?since=$since" | pretty '
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
d = json.load(sys.stdin)
for o in d.get("observations", []):
    print("%-6s %-12s %-11s %-7s %-9s %s" % (o.get("id"), o.get("sensor_id"), o.get("event_kind"), o.get("urgency"), o.get("confidence"), o.get("event_type")))
print("cursor: %s" % d.get("cursor"))
'
    ;;
  coverage)
    get /api/v1/coverage | pretty '
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
d = json.load(sys.stdin)
w = d.get("wifi", {})
s = d.get("subghz", {})
print("session_duration_s: %s" % d.get("session_duration_s"))
print("wifi (sequential hopping, one channel at a time):")
for c in w.get("channels", []):
    print("  ch %-3s observed_s=%-7s dwells=%-5s frames=%s" % (c.get("channel"), c.get("observed_s"), c.get("dwells"), c.get("frames")))
print("  switch_gaps=%s gap_total_s=%s" % (w.get("switch_gaps"), w.get("gap_total_s")))
print("subghz (sequential sweep, not simultaneous reception):")
for f in s.get("frequencies", []):
    print("  %-7s MHz observed_s=%-7s dwells=%s" % (f.get("frequency_mhz"), f.get("observed_s"), f.get("dwells")))
print("  sweep_cycles=%s gap_records=%s gap_total_s=%s" % (s.get("sweep_cycles"), s.get("gap_records"), s.get("gap_total_s")))
'
    ;;
  locks)
    get /api/v1/locks | pretty '
import sys, json, signal
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
d = json.load(sys.stdin)
print("receive_only:                 %s" % d.get("receive_only"))
print("daemon_writes_to_sensor:      %s" % d.get("daemon_writes_to_sensor"))
print("rx_lock_manifest_seen:        %s" % d.get("rx_lock_manifest_seen"))
print("last_reported_rx_lock:        %s" % d.get("last_reported_rx_lock"))
print("rx_lock_violation_events:     %s" % d.get("rx_lock_violation_events"))
print("sensor_lock_violation_count:  %s" % d.get("sensor_lock_violation_count"))
print("sensor_inbound_bytes_ignored: %s" % d.get("sensor_inbound_bytes_ignored"))
print("input:                        %s (%s, mode %s)" % (d.get("input_path"), d.get("input_state"), d.get("input_mode")))
print("input_connects/disconnects:   %s / %s" % (d.get("input_connects"), d.get("input_disconnects")))
print("partial_lines_dropped:        %s" % d.get("partial_lines_dropped"))
'
    ;;
  tail)
    need_curl
    secs=0
    since=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --seconds) secs="$2"; shift 2 ;;
        --since) since="$2"; shift 2 ;;
        *) echo "krestel-ctl: unknown tail option $1" >&2; exit 2 ;;
      esac
    done
    url="$BASE/api/v1/events/stream?max_secs=3600"
    [ -n "$since" ] && url="$url&since=$since"
    stream() { curl -sN "$url"; }
    if [ "$secs" != "0" ]; then
      if command -v python3 >/dev/null 2>&1; then
        timeout "$secs" curl -sN "$url" | python3 -u -c "$TAIL_PY" || true
      else
        timeout "$secs" curl -sN "$url" || true
      fi
    else
      if command -v python3 >/dev/null 2>&1; then
        stream | python3 -u -c "$TAIL_PY"
      else
        stream
      fi
    fi
    ;;
  export)
    id="${1:-}"
    [ -z "$id" ] && { echo "usage: krestel-ctl.sh export <inc-id|obs-id> [out.json]" >&2; exit 2; }
    case "$id" in *[!A-Za-z0-9_-]*) echo "krestel-ctl: bad id" >&2; exit 2 ;; esac
    if [ "$#" -ge 2 ]; then
      get "/api/v1/export/$id" > "$2"
      echo "wrote $2"
    else
      get "/api/v1/export/$id"
    fi
    ;;
  help|-h|--help)
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
    ;;
  *)
    echo "krestel-ctl: unknown command $cmd (try: health, incidents, observations, coverage, tail, export, locks)" >&2
    exit 2
    ;;
esac
