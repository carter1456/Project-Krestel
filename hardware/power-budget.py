#!/usr/bin/env python3
"""Project Krestel - battery runtime & power-budget calculator.

Every current value in this file is an ASSUMED / PLACEHOLDER estimate taken from
typical datasheet ranges and similar hobby builds. NONE of them are bench
measurements. Replace them with real multimeter readings during hardware
validation (see docs/power-budget.md), either by editing DEFAULTS below or by
passing the CLI flags (run with --help).

Model (energy based, so different rail voltages add up correctly):

    usable Wh   = capacity_mAh / 1000 * cell_voltage * derating
    battery W   = orbic_base_W + lcd_W + sensor_rail_5V_W / boost_efficiency
    runtime (h) = usable Wh / battery W

The Orbic RC400L itself (modem, LCD) runs straight off its Li-Ion cell. The
add-on sensors (USB hub, Wi-Fi monitor adapter, ESP32-S3, CC1101) run from the
regulated 5 V boost rail, so their power is divided by the boost efficiency to
get what the battery actually supplies.
"""

import argparse
import sys

# ---------------------------------------------------------------------------
# ASSUMED / PLACEHOLDER values - replace with multimeter readings!
# Currents are in mA on the rail named in the comment.
# ---------------------------------------------------------------------------
DEFAULTS = {
    # Battery
    "capacity_mah": 3000.0,      # PLACEHOLDER: rated RC400L pack capacity
    "cell_voltage": 3.7,         # rated Li-Ion voltage
    "derating": 0.87,            # usable fraction (aging, cutoff, cold) - 0.85..0.90 typical
    "boost_eff": 0.86,           # PLACEHOLDER: small 5 V boost efficiency at light load
    # Orbic RC400L base load, drawn from the battery (mA @ 3.7 V)
    "orbic_standby_ma": 60.0,    # ASSUMED: modem registered, screen off, no hotspot clients
    "orbic_idle_ma": 110.0,      # ASSUMED: modem active, light background work
    "orbic_active_ma": 160.0,    # ASSUMED: diag logging + dashboard daemon running
    "orbic_peak_ma": 230.0,      # ASSUMED: busy cellular + logging + writes
    # 1.4" LCD backlight, drawn from the battery (mA @ 3.7 V)
    "lcd_on_ma": 35.0,           # ASSUMED
    # 5 V sensor rail (mA @ 5 V)
    "hub_ma": 25.0,              # ASSUMED: SL2.1A / FE1.1s hub itself
    "hub_peak_ma": 30.0,
    "wifi_avg_ma": 110.0,        # ASSUMED: MT7601U/RT5370 monitor-mode average
    "wifi_peak_ma": 220.0,       # ASSUMED: Wi-Fi adapter RX peak
    "wifi_idle_ma": 70.0,        # ASSUMED: adapter powered, not hopping
    "esp_avg_ma": 75.0,          # ASSUMED: ESP32-S3 passive BLE scan average (Wi-Fi off)
    "esp_peak_ma": 130.0,        # ASSUMED: ESP32-S3 BLE scan window peak
    "esp_idle_ma": 45.0,         # ASSUMED: ESP32-S3 awake, BLE scan paused
    "cc_avg_ma": 17.0,           # ASSUMED: CC1101 RX ~15-18 mA, via ESP32 3.3 V LDO
    "cc_peak_ma": 19.0,          # ASSUMED: CC1101 RX peak
    "cc_idle_ma": 2.0,           # ASSUMED: CC1101 idle
    # Design margin applied to the 5 V peak when sizing the boost converter
    "peak_margin": 1.30,
}

SCENARIOS = [
    # name, orbic key, lcd duty (fraction of time on), wifi key, esp key, cc key
    ("Idle/Standby", "standby", 0.0, "idle", "idle", "idle"),
    ("Quiet Travel (LCD mostly off)", "idle", 0.10, "avg", "avg", "avg"),
    ("Typical Active Field Walk", "active", 0.30, "avg", "avg", "avg"),
    ("Peak All-Radios Scanning (LCD on)", "peak", 1.0, "peak", "peak", "peak"),
]


def build_parser():
    p = argparse.ArgumentParser(
        description="Project Krestel battery runtime & 5 V rail budget calculator "
                    "(all defaults are ASSUMED / PLACEHOLDER estimates).",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter)
    for key, val in DEFAULTS.items():
        p.add_argument("--" + key.replace("_", "-"), type=float, default=val,
                       help="ASSUMED / PLACEHOLDER")
    p.add_argument("--markdown", action="store_true",
                   help="print the scenario table as Markdown")
    return p


def sensor_rail_ma(a, wifi, esp, cc, peak=False):
    hub = a.hub_peak_ma if peak else a.hub_ma
    return (hub + getattr(a, "wifi_%s_ma" % wifi) + getattr(a, "esp_%s_ma" % esp)
            + getattr(a, "cc_%s_ma" % cc))


def fmt_runtime(h):
    hours = int(h)
    mins = int(round((h - hours) * 60))
    if mins == 60:
        hours, mins = hours + 1, 0
    return "%dh %02dm" % (hours, mins)


def main(argv=None):
    a = build_parser().parse_args(argv)
    rated_wh = a.capacity_mah / 1000.0 * a.cell_voltage
    usable_wh = rated_wh * a.derating

    rows = []
    for name, orbic, lcd_duty, wifi, esp, cc in SCENARIOS:
        orbic_ma = getattr(a, "orbic_%s_ma" % orbic)
        lcd_ma = a.lcd_on_ma * lcd_duty
        orbic_w = (orbic_ma + lcd_ma) / 1000.0 * a.cell_voltage
        rail_ma = sensor_rail_ma(a, wifi, esp, cc)
        rail_w = rail_ma / 1000.0 * 5.0
        batt_w = orbic_w + rail_w / a.boost_eff
        runtime = usable_wh / batt_w
        rows.append((name, orbic_ma + lcd_ma, rail_ma, batt_w, runtime))

    # 5 V rail peak: every sensor at its peak at the same moment.
    peak_rail_ma = sensor_rail_ma(a, "peak", "peak", "peak", peak=True)
    sized_ma = peak_rail_ma * a.peak_margin

    out = []
    out.append("Project Krestel - battery runtime & power budget")
    out.append("=" * 50)
    out.append("ALL CURRENT FIGURES ARE ASSUMED / PLACEHOLDER ESTIMATES, NOT BENCH MEASUREMENTS.")
    out.append("")
    out.append("Battery: %.0f mAh x %.2f V = %.2f Wh rated; derating %.0f%% -> %.2f Wh usable"
               % (a.capacity_mah, a.cell_voltage, rated_wh, a.derating * 100, usable_wh))
    out.append("Boost converter efficiency (ASSUMED): %.0f%%" % (a.boost_eff * 100))
    out.append("")
    hdr = ("Scenario", "Orbic+LCD mA@batt", "5V rail mA", "Battery W", "Runtime (est.)")
    table = [hdr] + [(n, "%.0f" % o, "%.0f" % r, "%.2f" % w, "%s (%.1f h)" % (fmt_runtime(t), t))
                     for n, o, r, w, t in rows]
    if a.markdown:
        out.append("| " + " | ".join(hdr) + " |")
        out.append("| :--- | ---: | ---: | ---: | ---: |")
        for r in table[1:]:
            out.append("| " + " | ".join(r) + " |")
    else:
        widths = [max(len(r[i]) for r in table) for i in range(len(hdr))]
        for i, r in enumerate(table):
            out.append("  ".join(c.ljust(widths[j]) if j == 0 else c.rjust(widths[j])
                                 for j, c in enumerate(r)))
            if i == 0:
                out.append("  ".join("-" * w for w in widths))
    out.append("")
    out.append("5 V rail peak (hub + Wi-Fi peak + ESP32-S3 peak + CC1101 peak, all at once):")
    out.append("  %.0f mA @ 5 V = %.2f W" % (peak_rail_ma, peak_rail_ma / 1000.0 * 5.0))
    out.append("  With %.0f%% design margin: %.0f mA @ 5 V" % ((a.peak_margin - 1) * 100, sized_ma))
    rec = 1.0 if sized_ma <= 1000 else (1.5 if sized_ma <= 1500 else 2.0)
    out.append("  Suggested boost converter continuous rating: >= %.1f A at 5 V "
               "(plus input headroom: battery-side peak ~%.2f A at %.1f V)"
               % (rec, sized_ma / 1000.0 * 5.0 / a.boost_eff / 3.3, 3.3))
    out.append("")
    out.append("Notes:")
    out.append("  * Replace every ASSUMED current with a multimeter reading from your own build.")
    out.append("  * Runtime ignores self-discharge, temperature, and cell aging beyond the derating.")
    out.append("  * The Orbic's own charging circuit and USB-C charging are not modeled here.")
    out.append("  * Example with real readings: python3 hardware/power-budget.py --wifi-avg-ma 125 --esp-avg-ma 80")
    print("\n".join(out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
