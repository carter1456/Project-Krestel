#!/usr/bin/env python3
"""Project Krestel bench sensor simulator (SIMULATED DATA, no radios involved).

Emits krestel-rf-compatible NDJSON v1.0 lines into a named FIFO or a PTY so
kresteld can be exercised end to end without any hardware:

  boot rx_lock_manifest -> heartbeats -> Sub-GHz coverage/gaps/repeated patterns
  -> passive BLE sightings -> Wi-Fi and cellular anomalies -> a high-confidence
  correlated cellular ("Stingray-style") escalation.

Usage:
  python3 scripts/sim-sensor-pty.py --fifo /tmp/krestel-sim.fifo [--speed 4] [--loop]
  python3 scripts/sim-sensor-pty.py --pty                 # prints the slave path
  python3 scripts/sim-sensor-pty.py --stdout              # just print the NDJSON

Options:
  --speed N          time multiplier (4 = four times faster than real time)
  --loop             repeat the scenario until stopped
  --once             play the scenario once (default)
  --partial-at N     after line N, write half a line, pause, then finish it
                     (tests that kresteld holds partial lines until newline)
  --drop-after N     close the output after N lines (tests disconnect handling)

Everything emitted is synthetic. Nothing here touches a radio or a real device.
"""
import argparse
import json
import os
import pty
import signal
import sys
import time
import tty

SESSION = "bench-sim-session"
RF_SESSION = "rf-51mbe0c7"
stop = False


def _stop(*_):
    global stop
    stop = True


def ev(sensor, mono, kind, ctx, meas, etype, urgency, ovi, reasons, conf, wall=None, session=None):
    return {
        "schema_version": "1.0",
        "sensor_id": sensor,
        "session_id": session or (RF_SESSION if sensor.startswith("esp32") or sensor == "krestel-rf" else SESSION),
        "monotonic_ms": int(mono),
        "wall_time": wall,
        "event_kind": kind,
        "radio_context": ctx,
        "measurements": meas,
        "classification": {"event_type": etype, "urgency": urgency, "observed_vs_inferred": ovi, "reasons": reasons},
        "confidence": conf,
    }


LOCK = {"receive_only": True, "rx_lock": True, "serial_rx_disabled": True, "ble_active_scan": False,
        "subghz_tx_compiled": False, "lock_violation_count": 0, "inbound_bytes_ignored": 0}


def scenario():
    """Return list of (delay_ms_before, event)."""
    out = []
    t = 1000

    def add(delay, e):
        out.append((delay, e))

    add(0, ev("krestel-rf", t, "status", {"radio": "system"}, dict(LOCK), "rx_lock_manifest", "green", "observed",
              ["boot: sensor firmware compiled with non-overridable receive-only lock"], "high"))
    freqs = [(315.0, "ISM315", 250), (433.92, "ISM433", 500), (868.0, "ISM868", 250), (915.0, "ISM915", 250)]
    hb = 0
    for cycle in range(6):
        for f, band, dwell in freqs:
            t += dwell
            add(dwell, ev("esp32-cc1101", t, "coverage", {"radio": "subghz", "frequency_mhz": f, "band": band},
                          {"planned_dwell_ms": dwell, "observed_ms": dwell - 2, "sequential_sweep": True,
                           "simultaneous_reception": False, "bursts": 0},
                          "subghz_dwell_coverage", "green", "observed",
                          ["sequential dwell on %.2f MHz for %d ms" % (f, dwell - 2)], "high"))
            if cycle == 2 and f == 433.92:
                add(10, ev("esp32-cc1101", t + 10, "observation", {"radio": "subghz", "frequency_mhz": 433.92, "band": "ISM433"},
                           {"rssi_peak_dbm": -61.0, "noise_floor_dbm": -101.0, "elevation_db": 40.0, "burst_ms": 6,
                            "repeats_in_window": 3, "repeat_window_ms": 10000, "modulation": "ook",
                            "timing_fingerprint": 2882343476},
                           "subghz_repeated_pattern", "yellow", "observed",
                           ["3 identical ook bursts within 10000 ms",
                            "repeated pattern only; repetition alone does not establish an attack"], "medium"))
            if cycle == 4 and f == 915.0:
                add(10, ev("esp32-cc1101", t + 10, "observation", {"radio": "subghz", "frequency_mhz": 915.0, "band": "ISM915"},
                           {"rssi_peak_dbm": -55.0, "noise_floor_dbm": -99.0, "elevation_db": 44.0, "burst_ms": 12,
                            "repeats_in_window": 5, "repeat_window_ms": 8000, "modulation": "ook"},
                           "subghz_repeated_pattern", "orange", "observed",
                           ["5 identical ook bursts within 8000 ms on 915 MHz"], "medium"))
            t += 12
            add(12, ev("esp32-cc1101", t, "gap", {"radio": "subghz", "frequency_mhz": f, "band": band},
                       {"gap_ms": 12, "gap_reason": "frequency_switch"}, "subghz_frequency_switch_gap", "green",
                       "observed", ["retune gap between sweep frequencies"], "high"))
        hb += 1
        add(5, ev("krestel-rf", t, "heartbeat", {"radio": "system"},
                  dict(LOCK, uptime_ms=t, free_heap_bytes=211000 - hb * 40, dropped_count=0, heartbeat_seq=hb),
                  "heartbeat", "green", "observed", ["periodic sensor heartbeat"], "high"))
        if cycle == 1:
            add(20, ev("esp32-ble0", t + 20, "observation", {"radio": "ble", "band": "2.4GHz"},
                       {"address": "4a:11:22:33:44:55", "address_type": "resolvable_private", "rssi_dbm": -70,
                        "connectable": False, "company_id": 76, "sightings": 1},
                       "ble_unknown_device", "yellow", "observed",
                       ["first sighting of this advertiser in the current tracking table",
                        "unknown device recorded as an observation only; not classified as suspicious"], "low"))
        if cycle == 3:
            add(20, ev("esp32-ble0", t + 20, "observation", {"radio": "ble", "band": "2.4GHz"},
                       {"address": "6f:aa:bb:cc:dd:ee", "address_type": "resolvable_private", "rssi_dbm": -62,
                        "sightings": 14, "seen_span_ms": 240000},
                       "ble_persistent_sighting", "yellow", "observed",
                       ["same advertiser fingerprint seen 14 times over 240 s while moving"], "medium"))
        if cycle == 0:
            for ch, fr in [(1, 2412.0), (6, 2437.0), (11, 2462.0)]:
                add(30, ev("wifi-mon0", t + 30, "coverage", {"radio": "wifi", "channel": ch, "frequency_mhz": fr, "band": "2.4GHz"},
                           {"planned_dwell_ms": 250, "observed_ms": 248, "frames": 90 + ch * 4,
                            "sequential_hopping": True, "simultaneous_channels": False},
                           "wifi_channel_coverage", "green", "observed",
                           ["single-channel radio observed channel %d for 248 ms" % ch], "high"))
            add(30, ev("cell-diag0", t + 40, "observation", {"radio": "cellular", "rat": "LTE", "band": "B13"},
                       {"serving_cell_id": 41203715, "tac": 41200, "pci": 311, "earfcn": 5230, "rsrp_dbm": -91.0},
                       "cell_serving_cell", "green", "observed", ["attached to serving cell 41203715"], "high"))
        if cycle == 2:
            add(20, ev("wifi-mon0", t + 20, "observation", {"radio": "wifi", "channel": 11, "frequency_mhz": 2462.0},
                       {"ssid": "Bench Cafe WiFi", "bssid": "02:1a:2b:3c:4d:5e", "rssi_dbm": -48, "security": "open",
                        "baseline_security": "wpa2-psk"},
                       "wifi_duplicate_ssid", "orange", "observed",
                       ["SSID advertised by 2 different BSSIDs", "security differs from baseline (open vs wpa2-psk)"], "medium"))
        if cycle == 3:
            add(20, ev("cell-diag0", t + 20, "observation", {"radio": "cellular", "rat": "LTE", "band": "B13"},
                       {"identity_requested": "imsi", "request_message": "identity_request", "prior_identity_in_use": "tmsi",
                        "serving_cell_id": 41203715, "tac": 41200, "direction": "downlink"},
                       "cell_identity_request_imsi", "orange", "observed",
                       ["network requested permanent identity (IMSI) while a temporary identity (TMSI) was in use",
                        "single indicator; surfaced immediately without waiting for corroboration"], "low"))
        if cycle == 5:
            add(20, ev("wifi-mon0", t + 20, "observation", {"radio": "wifi", "channel": 1},
                       {"ssid": "Bench Cafe WiFi", "deauth_frames": 42, "window_ms": 2000},
                       "wifi_deauth_flood", "orange", "observed", ["42 deauthentication frames in 2000 ms"], "high"))
            add(40, ev("cell-diag0", t + 40, "observation", {"radio": "cellular", "rat": "LTE", "band": "B13"},
                       {"identity_requested": "imsi", "cipher": "EEA0", "serving_cell_id": 41209999, "tac": 41999,
                        "rsrp_dbm": -62.0},
                       "cell_imsi_catcher_correlated", "red", "observed",
                       ["IMSI identity request followed by null cipher (EEA0) from a new, very strong cell",
                        "correlated across indicators; simulated bench escalation"], "high"))
    return out


class Sink:
    def __init__(self, fd):
        self.fd = fd

    def write(self, data: bytes):
        view = memoryview(data)
        while view and not stop:
            try:
                n = os.write(self.fd, view)
                view = view[n:]
            except BlockingIOError:
                time.sleep(0.01)
            except BrokenPipeError:
                raise


def open_fifo(path):
    if os.path.exists(path):
        if not stat_is_fifo(path):
            sys.exit("sim-sensor-pty: %s exists and is not a FIFO" % path)
    else:
        os.mkfifo(path, 0o600)
    sys.stderr.write("sim-sensor-pty: waiting for a reader on %s\n" % path)
    # Blocks until kresteld opens the FIFO for reading. Opened write-only by the simulator.
    fd = os.open(path, os.O_WRONLY)
    return fd


def stat_is_fifo(path):
    import stat
    return stat.S_ISFIFO(os.stat(path).st_mode)


def main():
    ap = argparse.ArgumentParser(description="Simulated krestel-rf NDJSON source for bench tests")
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--fifo")
    g.add_argument("--pty", action="store_true")
    g.add_argument("--stdout", action="store_true")
    ap.add_argument("--speed", type=float, default=4.0)
    ap.add_argument("--loop", action="store_true")
    ap.add_argument("--once", action="store_true")
    ap.add_argument("--partial-at", type=int, default=0)
    ap.add_argument("--drop-after", type=int, default=0)
    ap.add_argument("--pty-link", help="with --pty, write the slave path to this file")
    args = ap.parse_args()
    signal.signal(signal.SIGTERM, _stop)
    signal.signal(signal.SIGINT, _stop)
    signal.signal(signal.SIGPIPE, signal.SIG_IGN)

    master = None
    if args.stdout:
        fd = sys.stdout.fileno()
    elif args.fifo:
        fd = open_fifo(args.fifo)
    else:
        master, slave = pty.openpty()
        tty.setraw(slave)
        name = os.ttyname(slave)
        print(name, flush=True)
        if args.pty_link:
            with open(args.pty_link, "w") as f:
                f.write(name + "\n")
        fd = master
        sys.stderr.write("sim-sensor-pty: PTY slave %s (point kresteld live --input at it)\n" % name)
    sink = Sink(fd)
    speed = max(args.speed, 0.01)
    sent = 0
    loops = 0
    try:
        while not stop:
            loops += 1
            for delay, e in scenario():
                if stop:
                    break
                time.sleep(delay / 1000.0 / speed)
                e = dict(e)
                if loops > 1:
                    e["monotonic_ms"] += (loops - 1) * 60000
                line = (json.dumps(e, separators=(",", ":")) + "\n").encode()
                if args.partial_at and sent + 1 == args.partial_at:
                    half = len(line) // 2
                    sink.write(line[:half])
                    time.sleep(0.7)
                    sink.write(line[half:])
                else:
                    sink.write(line)
                sent += 1
                if args.drop_after and sent >= args.drop_after:
                    sys.stderr.write("sim-sensor-pty: dropping output after %d lines\n" % sent)
                    return
            if not args.loop:
                break
    except BrokenPipeError:
        sys.stderr.write("sim-sensor-pty: reader closed\n")
    finally:
        sys.stderr.write("sim-sensor-pty: sent %d simulated lines\n" % sent)
        if not args.stdout:
            try:
                os.close(fd)
            except OSError:
                pass


if __name__ == "__main__":
    main()
