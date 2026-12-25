# Project Krestel — Power Budget & Battery Runtime

> **Every current figure on this page is a placeholder estimate to replace with real multimeter
> measurements during hardware validation.** Nothing here was measured on a real RC400L or sensor.
> The defaults are **ASSUMED / PLACEHOLDER** values based on typical datasheet ranges.

Calculator: [`../hardware/power-budget.py`](../hardware/power-budget.py)

```bash
cd /workspace/project-krestel
python3 hardware/power-budget.py              # table below
python3 hardware/power-budget.py --markdown   # Markdown table
python3 hardware/power-budget.py --help       # every adjustable value
```

## How it works

* Usable energy = `3000 mAh × 3.7 V × 87% derating` = **9.66 Wh** (derating covers aging, cutoff voltage and cold; 85–90% is typical).
* The Orbic (modem, LCD) runs straight off its Li-Ion cell.
* The add-on sensors (USB hub, Wi-Fi monitor adapter, ESP32-S3, CC1101) run from the regulated **5 V boost rail**, so their power is divided by the boost efficiency (assumed **86%**) to get what the battery really supplies.
* Runtime = usable Wh ÷ total battery watts.

## Placeholder inputs (ASSUMED — replace with multimeter readings)

| Input | Default | Status |
| :--- | ---: | :--- |
| Battery capacity | 3000 mAh | PLACEHOLDER (pack rating) |
| Cell voltage | 3.7 V | Li-Ion rated voltage |
| Usable derating | 87% | ASSUMED |
| Boost efficiency | 86% | ASSUMED / PLACEHOLDER |
| Orbic base: standby / idle / active / peak | 60 / 110 / 160 / 230 mA @ battery | ASSUMED / PLACEHOLDER |
| 1.4" LCD on | +35 mA @ battery | ASSUMED / PLACEHOLDER |
| USB hub | 25 mA avg, 30 mA peak @ 5 V | ASSUMED / PLACEHOLDER |
| Wi-Fi monitor adapter | 70 idle / 110 avg / 220 peak mA @ 5 V | ASSUMED / PLACEHOLDER |
| ESP32-S3 (passive BLE scan) | 45 idle / 75 avg / 130 peak mA @ 5 V | ASSUMED / PLACEHOLDER |
| CC1101 (RX sweep, via ESP32 3.3 V regulator) | 2 idle / 17 avg / 19 peak mA | ASSUMED / PLACEHOLDER |
| Peak design margin | 30% | ASSUMED |

## Results — exact output of `python3 hardware/power-budget.py`

```text
Project Krestel - battery runtime & power budget
==================================================
ALL CURRENT FIGURES ARE ASSUMED / PLACEHOLDER ESTIMATES, NOT BENCH MEASUREMENTS.

Battery: 3000 mAh x 3.70 V = 11.10 Wh rated; derating 87% -> 9.66 Wh usable
Boost converter efficiency (ASSUMED): 86%

Scenario                           Orbic+LCD mA@batt  5V rail mA  Battery W  Runtime (est.)
---------------------------------  -----------------  ----------  ---------  --------------
Idle/Standby                                      60         142       1.05  9h 13m (9.2 h)
Quiet Travel (LCD mostly off)                    114         227       1.74  5h 33m (5.6 h)
Typical Active Field Walk                        170         227       1.95  4h 57m (5.0 h)
Peak All-Radios Scanning (LCD on)                265         394       3.27  2h 57m (3.0 h)

5 V rail peak (hub + Wi-Fi peak + ESP32-S3 peak + CC1101 peak, all at once):
  399 mA @ 5 V = 2.00 W
  With 30% design margin: 519 mA @ 5 V
  Suggested boost converter continuous rating: >= 1.0 A at 5 V (plus input headroom: battery-side peak ~0.91 A at 3.3 V)

Notes:
  * Replace every ASSUMED current with a multimeter reading from your own build.
  * Runtime ignores self-discharge, temperature, and cell aging beyond the derating.
  * The Orbic's own charging circuit and USB-C charging are not modeled here.
  * Example with real readings: python3 hardware/power-budget.py --wifi-avg-ma 125 --esp-avg-ma 80
```

### Scenario table

| Scenario | Orbic+LCD mA@batt | 5V rail mA | Battery W | Runtime (est.) |
| :--- | ---: | ---: | ---: | ---: |
| Idle/Standby | 60 | 142 | 1.05 | 9h 13m (9.2 h) |
| Quiet Travel (LCD mostly off) | 114 | 227 | 1.74 | 5h 33m (5.6 h) |
| Typical Active Field Walk | 170 | 227 | 1.95 | 4h 57m (5.0 h) |
| Peak All-Radios Scanning (LCD on) | 265 | 394 | 3.27 | 2h 57m (3.0 h) |

## What this means (placeholder estimates)

* **Idle/Standby:** about **9h 13m**.
* **Quiet Travel (LCD mostly off):** about **5h 33m**.
* **Typical Active Field Walk:** about **4h 57m**.
* **Peak All-Radios Scanning (LCD on):** about **2h 57m**.
* **5 V rail peak:** about **399 mA** (2.00 W) with every sensor at peak at once; **519 mA** with 30% margin. Buy a boost converter rated **≥ 1.0 A continuous at 5 V**. Battery-side input peak is roughly **0.91 A** at a low 3.3 V cell voltage.

## Plugging in real measurements

Measure each subsystem with a multimeter (or USB power meter) during hardware validation, then pass the readings:

```bash
python3 hardware/power-budget.py --orbic-active-ma 180 --wifi-avg-ma 125 --wifi-peak-ma 240 \
    --esp-avg-ma 80 --cc-avg-ma 16 --boost-eff 0.85 --derating 0.85
```

Suggested measurements:
1. Orbic alone, sensors unplugged: standby, idle, active logging, LCD on vs off (battery-side current).
2. 5 V rail with only the hub attached.
3. Add the Wi-Fi adapter: idle, then monitor-mode hopping (average and peak).
4. Add the ESP32-S3: BLE passive scan average and peak.
5. CC1101 RX current during the sweep.
6. Boost converter input vs output power to get real efficiency.
