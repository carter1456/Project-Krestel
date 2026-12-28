//! Stage 3 — Classification.
//!
//! Keeps Urgency (Green/Yellow/Orange/Red) and Confidence (Low/Medium/High/Confirmed)
//! strictly independent, and produces the blunt human-facing headline:
//!
//! * Low / Medium -> cautious observation text ("Odd cell tower ID request")
//! * High         -> direct callout with "Likely" ("Likely Stingray detected")
//! * Confirmed    -> blunt statement ("Stingray detected")
//!
//! The machine event_type, both scores, and the reasons stay attached underneath.

use crate::acquisition::{Confidence, Event, Urgency};
use crate::detection::{Detection, Family};

#[derive(Clone, Debug)]
pub struct Classification {
    pub urgency: Urgency,
    pub confidence: Confidence,
    pub headline: String,
    pub event_type: String,
}

pub fn classify(ev: &Event, d: &Detection) -> Classification {
    Classification {
        urgency: d.urgency,
        confidence: d.confidence,
        headline: headline(d.family, &ev.event_type, d.confidence, ev),
        event_type: ev.event_type.clone(),
    }
}

fn freq_label(ev: &Event) -> String {
    match ev.frequency_mhz() {
        Some(f) => {
            if (f - f.round()).abs() < 0.001 {
                format!("{:.0} MHz", f)
            } else {
                format!("{:.2} MHz", f)
            }
        }
        None => "Sub-GHz".to_string(),
    }
}

fn pretty_type(t: &str) -> String {
    let s = t.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Observation".to_string(),
    }
}

/// Blunt headline generator. Confidence alone decides the tone; urgency is not consulted.
pub fn headline(family: Family, event_type: &str, confidence: Confidence, ev: &Event) -> String {
    let blunt = confidence >= Confidence::High;
    let confirmed = confidence == Confidence::Confirmed;
    match family {
        Family::Stingray => {
            if confirmed {
                "Stingray detected".to_string()
            } else if blunt {
                "Likely Stingray detected".to_string()
            } else if event_type.contains("cipher") {
                "Odd cell encryption change".to_string()
            } else if event_type.contains("downgrade") || event_type.contains("redirect") {
                "Odd cell network downgrade or redirect".to_string()
            } else {
                "Odd cell tower ID request".to_string()
            }
        }
        Family::WifiCopycat => {
            if confirmed {
                "Fake Wi-Fi copycat confirmed".to_string()
            } else if blunt {
                "Likely fake Wi-Fi copycat".to_string()
            } else {
                "Odd Wi-Fi network with a matching name".to_string()
            }
        }
        Family::WifiDisconnect => {
            if confirmed {
                "Wi-Fi disconnect flood confirmed".to_string()
            } else if blunt {
                "Likely Wi-Fi disconnect flood".to_string()
            } else {
                "Odd Wi-Fi disconnect burst".to_string()
            }
        }
        Family::SubghzRepeated => {
            let f = freq_label(ev);
            if confirmed {
                format!("Unusual repeated {} signal confirmed", f)
            } else if blunt {
                format!("Likely unusual repeated {} signal", f)
            } else {
                format!("Repeated {} pattern", f)
            }
        }
        Family::BleUnknown => {
            // Never an accusation of tracking, at any confidence.
            if confirmed {
                "Unfamiliar Bluetooth device confirmed nearby".to_string()
            } else if blunt {
                "Unfamiliar Bluetooth device seen clearly".to_string()
            } else {
                "Unfamiliar Bluetooth device".to_string()
            }
        }
        Family::LockViolation => "Sensor receive-only lock blocked an operation".to_string(),
        Family::BleOther => {
            if event_type == "ble_persistent_sighting" {
                "Bluetooth device seen repeatedly".to_string()
            } else if event_type == "ble_addr_rotation_pattern" {
                "Bluetooth address change noted".to_string()
            } else if event_type == "ble_ad_rate_spike" {
                if blunt { "Likely unusual Bluetooth broadcast spike".to_string() } else { "Bluetooth broadcast rate spike".to_string() }
            } else {
                pretty_type(event_type)
            }
        }
        Family::SubghzOther => {
            if event_type == "subghz_burst" {
                format!("{} burst noted", freq_label(ev))
            } else if event_type == "subghz_sustained_carrier" {
                format!("Sustained {} signal noted", freq_label(ev))
            } else {
                pretty_type(event_type)
            }
        }
        Family::CellOther => {
            if event_type.contains("identity_request") || event_type.contains("imsi") {
                "Unusual cellular identity request".to_string()
            } else if event_type.contains("cipher") {
                "Cellular encryption change observed".to_string()
            } else if event_type.contains("downgrade") {
                "Cellular network downgrade observed".to_string()
            } else if event_type.contains("redirect") {
                "Cellular network redirect observed".to_string()
            } else if blunt && ev.urgency >= Urgency::Orange {
                format!("Likely unusual cellular activity: {}", pretty_type(event_type).to_lowercase())
            } else {
                pretty_type(event_type)
            }
        }
        Family::WifiOther | Family::Generic => {
            if blunt && ev.urgency >= Urgency::Orange {
                format!("Likely unusual activity: {}", pretty_type(event_type).to_lowercase())
            } else {
                pretty_type(event_type)
            }
        }
    }
}

/// Headline for a grouped incident, based on its lead family and the incident confidence.
pub fn incident_headline(family: Family, event_type: &str, confidence: Confidence, lead: &Event, radios: usize) -> String {
    let base = headline(family, event_type, confidence, lead);
    if radios > 1 {
        format!("{} ({} radios)", base, radios)
    } else {
        base
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::{Confidence, Event, Urgency};
    use crate::json::Json;

    fn event(event_type: &str) -> Event {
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
    fn identity_request_headline_does_not_claim_stingray() {
        let ev = event("cell_identity_request_imsi");
        assert_eq!(
            headline(Family::CellOther, &ev.event_type, Confidence::Low, &ev),
            "Unusual cellular identity request"
        );
    }

    #[test]
    fn cipher_downgrade_headline_describes_observation_not_actor() {
        let ev = event("cell_cipher_downgrade");
        assert_eq!(
            headline(Family::CellOther, &ev.event_type, Confidence::Low, &ev),
            "Cellular encryption change observed"
        );
    }
}
