#!/usr/bin/env bash
# Project Krestel — zero-hardware bench loop.
#
#   scripts/run-bench.sh                 # simulated sensor -> FIFO -> kresteld live -> dashboard
#   scripts/run-bench.sh --smoke-test    # same, then check the API/dashboard and exit
#   scripts/run-bench.sh --pty           # use a pseudo-terminal instead of a FIFO
#   scripts/run-bench.sh --port 8790 --speed 2 --once
#
# SIMULATED DATA ONLY: the "sensor" is scripts/sim-sensor-pty.py. Nothing here runs
# on an Orbic RC400L or on real radios.

set -u
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
port=8787
speed=4
mode=fifo
smoke=0
loop_flag="--loop"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --smoke-test) smoke=1 ;;
    --pty) mode=pty ;;
    --port) port="$2"; shift ;;
    --speed) speed="$2"; shift ;;
    --once) loop_flag="--once" ;;
    -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "run-bench: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

bin="$root/daemon/kresteld/target/release/kresteld"
if [ ! -x "$bin" ]; then
  echo "run-bench: building kresteld (release)..."
  (cd "$root/daemon/kresteld" && cargo build --release) || exit 1
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/krestel-bench.XXXXXX")"
data="$work/data"
fifo="$work/sensor.fifo"
daemon_pid=""
sim_pid=""

cleanup() {
  trap - EXIT INT TERM
  [ -n "$sim_pid" ] && kill "$sim_pid" 2>/dev/null
  [ -n "$daemon_pid" ] && kill "$daemon_pid" 2>/dev/null
  wait 2>/dev/null
  if [ "$smoke" = "1" ]; then rm -rf "$work"; else echo "run-bench: logs and data kept in $work"; fi
}
trap cleanup EXIT INT TERM

input=""
if [ "$mode" = "fifo" ]; then
  mkfifo "$fifo"
  input="$fifo"
  python3 "$root/scripts/sim-sensor-pty.py" --fifo "$fifo" --speed "$speed" $loop_flag >"$work/sim.log" 2>&1 &
  sim_pid=$!
else
  python3 "$root/scripts/sim-sensor-pty.py" --pty --pty-link "$work/slave" --speed "$speed" $loop_flag >"$work/sim.log" 2>&1 &
  sim_pid=$!
  for _ in $(seq 1 50); do [ -s "$work/slave" ] && break; sleep 0.1; done
  input="$(cat "$work/slave")"
fi

"$bin" live --input "$input" --data-dir "$data" --bind "127.0.0.1:$port" --web-dir "$root/web" >"$work/kresteld.log" 2>&1 &
daemon_pid=$!

url="http://127.0.0.1:$port"
for _ in $(seq 1 50); do
  curl -fsS "$url/api/v1/health" >/dev/null 2>&1 && break
  sleep 0.1
done

echo "run-bench: SIMULATED sensor input ($mode: $input) -> kresteld live"
echo "run-bench: dashboard  $url/        (badge should say LIVE DAEMON)"
echo "run-bench: shell      KRESTELD_URL=$url $root/scripts/krestel-ctl.sh health|incidents|coverage|tail|locks"
echo "run-bench: logs       $work"

if [ "$smoke" = "1" ]; then
  fail=0
  check() {
    local label="$1"; shift
    if "$@" >/dev/null 2>&1; then echo "PASS  $label"; else echo "FAIL  $label"; fail=1; fi
  }
  # Wait until the simulated escalation has been ingested.
  for _ in $(seq 1 100); do
    n="$(curl -fsS "$url/api/v1/incidents" 2>/dev/null | python3 -c 'import sys,json; print(len(json.load(sys.stdin)["incidents"]))' 2>/dev/null || echo 0)"
    red="$(curl -fsS "$url/api/v1/incidents" 2>/dev/null | grep -c '"urgency":"red"' || true)"
    [ "${red:-0}" -gt 0 ] && break
    sleep 0.3
  done
  export KRESTELD_URL="$url"
  echo "--- health"; "$root/scripts/krestel-ctl.sh" health
  echo "--- incidents"; "$root/scripts/krestel-ctl.sh" incidents | head -6
  echo "--- locks"; "$root/scripts/krestel-ctl.sh" locks
  check "health reports ok + receive_only" bash -c "curl -fsS '$url/api/v1/health' | grep -q '\"status\":\"ok\"' && curl -fsS '$url/api/v1/health' | grep -q '\"receive_only\":true'"
  check "incidents include high-confidence red escalation" bash -c "curl -fsS '$url/api/v1/incidents' | grep -q '\"urgency\":\"red\"'"
  check "observations cursor endpoint" bash -c "curl -fsS '$url/api/v1/observations?since=0' | grep -q '\"observations\"'"
  check "coverage endpoint" bash -c "curl -fsS '$url/api/v1/coverage' | grep -q '\"subghz\"'"
  check "session is dashboard-shaped live data" bash -c "curl -fsS '$url/api/v1/session' | grep -q '\"is_example_data\":false' && curl -fsS '$url/api/v1/session' | grep -q '\"sessions\":\[{'"
  check "locks endpoint shows manifest + zero violations" bash -c "curl -fsS '$url/api/v1/locks' | grep -q '\"rx_lock_manifest_seen\":true' && curl -fsS '$url/api/v1/locks' | grep -q '\"rx_lock_violation_events\":0'"
  sse="$(timeout 4 curl -sN "$url/api/v1/events/stream?since=0&max_secs=3" || true)"
  if printf '%s' "$sse" | grep -q 'event: observation'; then echo "PASS  SSE /api/v1/events/stream delivers observations"; else echo "FAIL  SSE stream"; fail=1; fi
  printf '%s\n' "$sse" | grep '^data: ' | head -2 | cut -c1-160
  echo "--- tail (2 s)"; "$root/scripts/krestel-ctl.sh" tail --seconds 2 --since 0 | head -3
  hdr="$(curl -sS -D - -o /dev/null "$url/")"
  printf '%s' "$hdr" | grep -i '^HTTP/' | tr -d '\r'
  printf '%s' "$hdr" | grep -i '^content-type' | tr -d '\r'
  if printf '%s' "$hdr" | grep -q "Content-Security-Policy: default-src 'self'" && printf '%s' "$hdr" | grep -qi 'X-Content-Type-Options: nosniff' && printf '%s' "$hdr" | grep -qi 'text/html'; then
    echo "PASS  dashboard / served with strict CSP + nosniff"
  else echo "FAIL  dashboard headers"; fail=1; fi
  check "app.js served as JavaScript" bash -c "curl -sS -D - -o /dev/null '$url/app.js' | grep -qi 'content-type: text/javascript'"
  code="$(curl -s -o /dev/null -w '%{http_code}' --path-as-is "$url/../daemon/kresteld/Cargo.toml")"
  code2="$(curl -s -o /dev/null -w '%{http_code}' --path-as-is "$url/%2e%2e/daemon/kresteld/Cargo.toml")"
  if [ "$code" = "404" ] && [ "$code2" = "404" ]; then echo "PASS  directory traversal blocked ($code / $code2)"; else echo "FAIL  traversal $code $code2"; fail=1; fi
  for m in POST PUT DELETE; do
    c="$(curl -s -o /dev/null -w '%{http_code}' -X "$m" "$url/api/v1/health")"
    if [ "$c" = "405" ]; then echo "PASS  $m -> 405"; else echo "FAIL  $m -> $c"; fail=1; fi
  done
  obs="$(curl -fsS "$url/api/v1/health" | python3 -c 'import sys,json; print(json.load(sys.stdin)["observations"])')"
  echo "observations stored from simulated FIFO/PTY input: $obs"
  if [ "$fail" = "0" ]; then echo "SMOKE TEST PASSED (simulated input, not real hardware)"; exit 0; fi
  echo "SMOKE TEST FAILED"; cat "$work/kresteld.log"; exit 1
fi

echo "run-bench: running; press Ctrl-C to stop."
wait "$daemon_pid"
