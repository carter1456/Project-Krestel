# Project Krestel — Pocket alerts, buzz, and LED patterns

This is the plain-English guide to how the pocket unit gets your attention. The pattern engine lives in `daemon/kresteld/src/alerts.rs`. It decides what the vibration motor, status LED, and 1.4" screen should do. It does not transmit anything.

Urgency decides **how loudly** the device reacts. Confidence decides **how blunt the headline is**. They are separate: a Red / Low alert can buzz urgently and still say "Odd cell tower ID request", while a later High or Confirmed result can say "Likely Stingray detected" or "Stingray detected".

## Patterns by urgency

| Urgency | Vibration | LED | Screen |
| :--- | :--- | :--- | :--- |
| **Green** | Off | Steady dim green dot | Status dot only |
| **Yellow** | Silent by default. In the Aggressive Field profile, one gentle **60 ms** tap | Single soft amber blink | Banner |
| **Orange** | Double pulse: **120 ms ON, 90 ms OFF, 120 ms ON** | Amber strobe | Banner |
| **Red** | Triple burst: **220 ms ON, 80 ms OFF, 220 ms ON, 80 ms OFF, 300 ms ON** | Red pulse | Banner |

Red means "look soon", not "this is proven". The headline and the Confidence pill underneath say how sure the device is.

## Alert profiles

| Profile | Yellow | Orange | Red |
| :--- | :--- | :--- | :--- |
| **Quiet Travel** (`quiet_travel`) | Silent, LED stays the dim green dot | Double pulse, soft amber blink instead of a strobe | Triple burst + red pulse |
| **Balanced** (`balanced`, default) | Silent, soft amber blink | Double pulse + amber strobe | Triple burst + red pulse |
| **Aggressive Field** (`aggressive_field`) | Gentle 60 ms tap + soft amber blink | Double pulse + amber strobe | Triple burst + red pulse |

Profiles only change how the pocket unit signals. They do not drop observations, and they do not change stored Urgency or Confidence.

## Stealth mode

With stealth on, the screen stays dark and the LED stays off. Vibration still follows the pattern for Orange and Red (and the gentle Yellow tap if the Aggressive Field profile is selected). Use it when you do not want the device lighting up in a pocket or bag.

## Quiet hours

Quiet hours are a local time range, including ranges that cross midnight (for example 22:00 to 07:00). During quiet hours, vibration is silenced. The LED and screen can still show the alert unless stealth mode is also on. The alert is still logged.

## Cooldown and dedup

One noisy burst should not buzz forever.

* Each alert has a key for its incident.
* If the same key fires again within the cooldown (default 30 seconds) at the same or lower urgency, the new buzz and LED action is suppressed and recorded as `cooldown`.
* If urgency goes **up** (for example Orange to Red), the alert fires even during the cooldown.
* Suppressed alerts are still stored, so the dashboard can show that something repeated.

## Button acknowledge (5s+ hold)

Holding the physical button for 5 seconds or more acknowledges the current alert banner.

* The banner is silenced.
* The full record stays logged. Acknowledge never deletes observations, incidents, or alert history.
* Later repeats of the same alert stay silent unless urgency escalates.

The hardware button is not wired in this skeleton. The same action is available to tests through the alert engine's acknowledge call.

## Optional local phone notification

Phone notifications are **off by default**. When turned on, and only for a delivered Orange or Red alert, the engine attaches a small JSON payload meant for a local connection to your phone. It does not use cloud services or credentials.

Example:

```json
{
  "type": "krestel.local_alert",
  "transport": "local_only",
  "title": "Likely Stingray detected",
  "urgency": "Red",
  "confidence": "High",
  "host_ms": 300000,
  "body": "Red urgency, High confidence"
}
```

The title is the same blunt headline shown on the device.

## What gets logged

Every alert decision is stored in the `alerts` table, including suppressed ones, with the pattern, profile, and suppression reason (`cooldown`, `acknowledged`, or `green_no_alert`). `GET /api/v1/alerts` returns that log. The API is read-only.
