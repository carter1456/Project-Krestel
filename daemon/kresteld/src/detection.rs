//! Stage 2 — Detection.
//!
//! Aggressive, single-indicator-preserving hooks for the four radios:
//! cell-diag0, wifi-mon0, esp32-cc1101, esp32-ble0 (plus krestel-rf status).
//!
//! Rules this stage enforces:
//! * A single unusual indicator is surfaced immediately. Nothing is hidden just
//!   because confidence is low or because other indicators have not shown up yet.
//! * Low-confidence observations are never dropped.
//! * subghz_repeated_pattern stays a *repeated pattern*, never an automatic replay claim.
//! * ble_unknown_device stays an *observation*, never a tracking accusation.
//! * 433.92 MHz consumer traffic stays visible at low-to-moderate urgency.
//! * Heartbeats from krestel-rf are checked for the receive-only lock fields.

use crate::acquisition::{Confidence, Event, Urgency};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Stingray,
    CellOther,
    WifiCopycat,
    WifiDisconnect,
    WifiOther,
    SubghzRepeated,
    SubghzOther,
    BleUnknown,
    BleOther,
    LockViolation,
    Generic,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Family::Stingray => "stingray",
            Family::CellOther => "cell_other",
            Family::WifiCopycat => "wifi_copycat",
            Family::WifiDisconnect => "wifi_disconnect",
            Family::WifiOther => "wifi_other",
            Family::SubghzRepeated => "subghz_repeated",
            Family::SubghzOther => "subghz_other",
            Family::BleUnknown => "ble_unknown",
            Family::BleOther => "ble_other",
            Family::LockViolation => "lock_violation",
            Family::Generic => "generic",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Detection {
    pub family: Family,
    /// Host monotonic time used for correlation (equals sensor time when clocks match).
    pub host_ms: u64,
    /// Urgency after daemon policy (never lower than the sensor's, except documented caps).
    pub urgency: Urgency,
    /// Confidence after daemon policy. Sensors never assign Confirmed; neither does this stage.
    pub confidence: Confidence,
    /// Daemon notes explaining policy decisions. Appended, never replacing sensor reasons.
    pub notes: Vec<String>,
    /// True if this record should be considered for incident grouping and pocket alerts.
    pub alertable: bool,
    /// True if the observation is preserved but considered routine background.
    pub routine: bool,
}

fn has_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| hay.contains(n))
}

pub fn family_for(ev: &Event) -> Family {
    let t = ev.event_type.as_str();
    if t == "rx_lock_violation" {
        return Family::LockViolation;
    }
    match ev.radio.as_str() {
        "cellular" => {
            // A single suspicious cellular indicator is not enough to identify
            // a specific interception system. Reserve this family for explicit
            // Stingray / IMSI-catcher signatures; preserve other indicators as
            // cellular observations for review.
            if has_any(t, &["stingray", "imsi_catcher"]) {
                Family::Stingray
            } else {
                Family::CellOther
            }
        }
        "wifi" => {
            if has_any(t, &["duplicate_ssid", "evil_twin", "copycat", "security_mismatch", "rogue_ap"]) {
                Family::WifiCopycat
            } else if has_any(t, &["deauth", "disassoc", "disconnect"]) {
                Family::WifiDisconnect
            } else {
                Family::WifiOther
            }
        }
        "subghz" => {
            if t == "subghz_repeated_pattern" {
                Family::SubghzRepeated
            } else {
                Family::SubghzOther
            }
        }
        "ble" => {
            if t == "ble_unknown_device" {
                Family::BleUnknown
            } else {
                Family::BleOther
            }
        }
        _ => Family::Generic,
    }
}

/// Sensor lock status read from a krestel-rf heartbeat or manifest.
#[derive(Clone, Debug, PartialEq)]
pub enum LockReport {
    Locked,
    Unlocked(String),
    Incomplete(String),
    NotReported,
}

pub fn lock_report(ev: &Event) -> LockReport {
    let m = match ev.measurements() {
        Some(m) => m,
        None => return LockReport::NotReported,
    };

    let fields = [
        ("rx_lock", true),
        ("serial_rx_disabled", true),
        ("ble_active_scan", false),
        ("subghz_tx_compiled", false),
    ];
    let present = fields.iter().filter(|(key, _)| m.get(key).is_some()).count();
    if present == 0 {
        return LockReport::NotReported;
    }

    let mut unsafe_fields = Vec::new();
    let mut missing_or_invalid = Vec::new();
    for (key, expected) in fields {
        match m.get(key).and_then(|value| value.as_bool()) {
            Some(actual) if actual == expected => {}
            Some(_) => unsafe_fields.push(format!("{}={}", key, !expected)),
            None if m.get(key).is_none() => missing_or_invalid.push(format!("{} missing", key)),
            None => missing_or_invalid.push(format!("{} is not a boolean", key)),
        }
    }

    // Explicit unsafe values are actionable even if the report is also incomplete.
    if !unsafe_fields.is_empty() {
        return LockReport::Unlocked(unsafe_fields.join(", "));
    }
    if !missing_or_invalid.is_empty() {
        return LockReport::Incomplete(missing_or_invalid.join(", "));
    }
    LockReport::Locked
}

fn is_433(ev: &Event) -> bool {
    ev.frequency_mhz().map(|f| (f - 433.92).abs() < 0.5).unwrap_or(false)
}

/// Run the per-radio detection hook. Always returns a Detection; never filters out
/// a low-confidence observation.
pub fn detect(ev: &Event, host_ms: u64) -> Detection {
    let family = family_for(ev);
    let mut d = Detection {
        family,
        host_ms,
        urgency: ev.urgency,
        confidence: ev.confidence,
        notes: Vec::new(),
        alertable: ev.event_kind == "observation" || ev.event_type == "rx_lock_violation",
        routine: false,
    };

    // Sensors never assign Confirmed. If one claims it, keep the record but note it.
    if ev.confidence == Confidence::Confirmed && ev.observed_vs_inferred == "observed" && ev.sensor_id != "kresteld" {
        d.notes.push("sensor reported confirmed; confirmation is normally assigned only after independent review".into());
    }

    match ev.sensor_id.as_str() {
        "cell-diag0" => detect_cell(ev, &mut d),
        "wifi-mon0" => detect_wifi(ev, &mut d),
        "esp32-cc1101" => detect_subghz(ev, &mut d),
        "esp32-ble0" => detect_ble(ev, &mut d),
        "krestel-rf" => detect_rf_status(ev, &mut d),
        other => d.notes.push(format!("unrecognized sensor_id '{}'; kept as generic observation", other)),
    }

    let degraded_rf_status = ev.sensor_id == "krestel-rf"
        && (ev.event_kind == "heartbeat" || ev.event_type == "rx_lock_manifest")
        && !matches!(lock_report(ev), LockReport::Locked);
    if matches!(ev.event_kind.as_str(), "heartbeat" | "coverage" | "gap")
        && ev.event_type != "rx_lock_violation"
        && !degraded_rf_status
    {
        d.alertable = false;
        d.routine = true;
    }
    if d.urgency == Urgency::Green && ev.event_type != "rx_lock_violation" {
        // Green observations are still stored; they just do not raise a pocket alert.
        d.alertable = false;
    }
    d
}

fn detect_cell(ev: &Event, d: &mut Detection) {
    if ev.event_kind != "observation" {
        return;
    }
    if d.family == Family::Stingray
        || has_any(&ev.event_type, &["identity_request", "imsi", "cipher", "downgrade", "redirect"])
    {
        d.notes.push("cellular indicator surfaced immediately; this observation alone does not identify an interception system".into());
        if let Some(id) = ev.meas_str("identity_requested") {
            d.notes.push(format!("identity requested: {}", id));
        }
        if let Some(c) = ev.meas_str("cipher") {
            d.notes.push(format!("cipher reported: {}", c));
        }
    }
    // Unfamiliar serving cells are baseline context, not automatically malicious.
    if ev.event_type.contains("serving_cell") || ev.event_type.contains("tac_change") {
        d.notes.push("serving-cell / TAC change recorded for baseline comparison; an unfamiliar tower is not inherently malicious".into());
    }
}

fn detect_wifi(ev: &Event, d: &mut Detection) {
    if ev.event_kind == "coverage" || ev.event_kind == "gap" {
        d.notes.push("single-channel radio: coverage applies only to the channel observed during this dwell".into());
        return;
    }
    if d.family == Family::WifiCopycat {
        d.notes.push("SSID seen with differing BSSID/security/vendor details; recorded for review".into());
    }
    if d.family == Family::WifiDisconnect {
        d.notes.push("disconnect/disassociation frames observed passively".into());
    }
}

fn detect_subghz(ev: &Event, d: &mut Detection) {
    if ev.event_kind == "coverage" || ev.event_kind == "gap" {
        d.notes.push("sequential sweep: this record covers one frequency only, not simultaneous reception".into());
        return;
    }
    if d.family == Family::SubghzRepeated {
        d.notes.push("repeated identical bursts recorded as a repeated pattern; repetition alone does not establish a replay".into());
    }
    if is_433(ev) && ev.event_kind == "observation" {
        if d.urgency > Urgency::Yellow {
            d.notes.push(format!(
                "433.92 MHz is a busy consumer band; urgency capped at Yellow (sensor reported {})",
                d.urgency.label()
            ));
            d.urgency = Urgency::Yellow;
        } else {
            d.notes.push("433.92 MHz consumer band; kept visible at low-to-moderate urgency".into());
        }
    }
}

fn detect_ble(ev: &Event, d: &mut Detection) {
    if ev.event_kind != "observation" {
        return;
    }
    match ev.event_type.as_str() {
        "ble_unknown_device" => {
            d.notes.push("unfamiliar Bluetooth device recorded as an observation only; not classified as tracking".into());
        }
        "ble_persistent_sighting" => {
            d.notes.push("persistent sighting kept for later review; persistence alone does not indicate tracking".into());
        }
        "ble_addr_rotation_pattern" => {
            d.notes.push("address rotation is normal for many Bluetooth devices; pattern recorded, not a tracking accusation".into());
        }
        _ => {}
    }
}

fn detect_rf_status(ev: &Event, d: &mut Detection) {
    if ev.event_type == "rx_lock_violation" {
        d.urgency = Urgency::Red;
        d.alertable = true;
        d.notes.push("sensor reported a refused radio operation (receive-only lock)".into());
        return;
    }
    if ev.event_kind == "heartbeat" || ev.event_type == "rx_lock_manifest" {
        match lock_report(ev) {
            LockReport::Locked => d.notes.push("sensor reports receive-only lock active".into()),
            LockReport::Unlocked(why) => {
                d.notes.push(format!("sensor lock report shows unlocked build ({}); sensor flagged degraded", why));
                d.urgency = d.urgency.max(Urgency::Orange);
                d.alertable = true;
                d.routine = false;
            }
            LockReport::Incomplete(why) => {
                d.notes.push(format!("sensor lock report is incomplete or malformed ({}); receive-only state cannot be verified", why));
                d.urgency = d.urgency.max(Urgency::Orange);
                d.alertable = true;
                d.routine = false;
            }
            LockReport::NotReported => {
                d.notes.push("sensor heartbeat did not include receive-only lock fields; receive-only state cannot be verified".into());
                d.urgency = d.urgency.max(Urgency::Orange);
                d.alertable = true;
                d.routine = false;
            }
        }
    }
}


#[cfg(test)]
mod cellular_classification_tests {
    use super::*;
    use crate::acquisition::{Confidence, Event, Urgency};
    use crate::json::Json;

    fn cellular_event(event_type: &str) -> Event {
        Event {
            schema_version: "1.0".into(),
            sensor_id: "cell-diag0".into(),
            session_id: "test-session".into(),
            monotonic_ms: 1,
            wall_time: None,
            event_kind: "observation".into(),
            radio: "cellular".into(),
            event_type: event_type.into(),
            urgency: Urgency::Orange,
            observed_vs_inferred: "observed".into(),
            reasons: Vec::new(),
            confidence: Confidence::Low,
            raw: Json::Null,
            raw_line: String::new(),
        }
    }

    #[test]
    fn identity_request_is_not_mislabelled_as_stingray() {
        let ev = cellular_event("cell_identity_request_imsi");
        assert_eq!(family_for(&ev), Family::CellOther);
        let d = detect(&ev, 1);
        assert!(d.notes.iter().any(|n| n.contains("does not identify an interception system")));
    }

    #[test]
    fn explicit_interception_signature_keeps_specific_family() {
        let ev = cellular_event("stingray_signature");
        assert_eq!(family_for(&ev), Family::Stingray);
    }

    #[test]
    fn generic_cipher_downgrade_is_not_mislabelled_as_stingray() {
        let ev = cellular_event("cell_cipher_downgrade");
        assert_eq!(family_for(&ev), Family::CellOther);
    }
}
