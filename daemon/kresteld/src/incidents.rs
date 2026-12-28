//! Stage 4a — Incident management.
//!
//! Groups related alertable observations that fall within a configurable
//! monotonic_ms correlation window. Raw observations are always stored separately;
//! grouping only adds incident rows and membership links.

use crate::acquisition::{Confidence, Urgency};
use crate::detection::Family;

#[derive(Clone, Debug)]
pub struct Member {
    pub observation_id: i64,
    pub host_ms: u64,
    pub radio: String,
    pub sensor_id: String,
    pub event_type: String,
    pub family: Family,
    pub urgency: Urgency,
    pub confidence: Confidence,
    pub headline: String,
}

#[derive(Clone, Debug)]
pub struct Incident {
    pub id: i64,
    pub session_id: String,
    pub start_host_ms: u64,
    pub end_host_ms: u64,
    pub urgency: Urgency,
    pub confidence: Confidence,
    pub event_type: String,
    pub family: Family,
    pub headline: String,
    pub radios: Vec<String>,
    pub reasons: Vec<String>,
    pub members: Vec<i64>,
    pub acknowledged: bool,
    pub dirty: bool,
}

pub struct Correlator {
    pub window_ms: u64,
    open: Vec<Incident>,
    next_temp: i64,
}

impl Correlator {
    pub fn new(window_ms: u64) -> Self {
        Correlator { window_ms, open: Vec::new(), next_temp: -1 }
    }

    fn related(inc: &Incident, m: &Member) -> bool {
        // Time proximity is a candidate filter, not evidence that two radios share
        // a cause. Until observations carry a validated cross-radio correlation key,
        // only observations from the same radio are merged. This prevents unrelated
        // BLE/Wi-Fi/cellular activity in a busy environment becoming one incident.
        // Cross-radio context remains available in the raw timeline and can be linked
        // later when a concrete shared identifier or independently justified rule exists.
        inc.radios.iter().any(|r| r == &m.radio)
    }

    fn within(&self, inc: &Incident, t: u64) -> bool {
        let w = self.window_ms;
        if t >= inc.start_host_ms {
            t - inc.end_host_ms.min(t) <= w && t <= inc.end_host_ms.saturating_add(w)
        } else {
            inc.start_host_ms - t <= w
        }
    }

    /// Add an alertable observation. Returns the incident index it belongs to.
    pub fn add(&mut self, session_id: &str, m: Member) -> usize {
        let mut found: Option<usize> = None;
        for (i, inc) in self.open.iter().enumerate() {
            if inc.session_id == session_id && self.within(inc, m.host_ms) && Self::related(inc, &m) {
                found = Some(i);
                break;
            }
        }
        let idx = match found {
            Some(i) => i,
            None => {
                let id = self.next_temp;
                self.next_temp -= 1;
                self.open.push(Incident {
                    id,
                    session_id: session_id.to_string(),
                    start_host_ms: m.host_ms,
                    end_host_ms: m.host_ms,
                    urgency: m.urgency,
                    confidence: m.confidence,
                    event_type: m.event_type.clone(),
                    family: m.family,
                    headline: m.headline.clone(),
                    radios: Vec::new(),
                    reasons: Vec::new(),
                    members: Vec::new(),
                    acknowledged: false,
                    dirty: true,
                });
                self.open.len() - 1
            }
        };
        let inc = &mut self.open[idx];
        inc.start_host_ms = inc.start_host_ms.min(m.host_ms);
        inc.end_host_ms = inc.end_host_ms.max(m.host_ms);
        let prev_urgency = inc.urgency;
        if m.urgency > inc.urgency {
            inc.urgency = m.urgency;
        }
        if !inc.radios.iter().any(|r| r == &m.radio) {
            inc.radios.push(m.radio.clone());
        }
        // Lead event: highest urgency, then highest confidence. A nearby but less
        // urgent observation must not rename the incident.
        let better_lead = inc.members.is_empty()
            || m.urgency > prev_urgency
            || (m.urgency == prev_urgency && m.confidence > inc.confidence && !inc.members.is_empty());
        if better_lead {
            inc.event_type = m.event_type.clone();
            inc.family = m.family;
            inc.headline = m.headline.clone();
        }
        if m.confidence > inc.confidence {
            inc.confidence = m.confidence;
        }
        if !inc.members.contains(&m.observation_id) {
            inc.members.push(m.observation_id);
        }
        inc.reasons.push(format!("{} {} at {} ms: {}", m.radio, m.event_type, m.host_ms, m.headline));
        inc.dirty = true;
        idx
    }

    pub fn incidents(&self) -> &[Incident] {
        &self.open
    }
    pub fn incidents_mut(&mut self) -> &mut [Incident] {
        &mut self.open
    }

    /// Note cross-radio grouping without changing Urgency or Confidence.
    /// Those two scores stay exactly what the observations carried.
    pub fn note_cross_radio(inc: &mut Incident) {
        if inc.radios.len() > 1 {
            let note = format!(
                "grouped with related activity from {} radios inside the {} ms correlation window; scores unchanged",
                inc.radios.len(),
                0
            );
            let _ = note;
            if !inc.reasons.iter().any(|r| r.starts_with("grouped with related activity")) {
                inc.reasons.push(format!(
                    "grouped with related activity from {} radios inside the correlation window; urgency and confidence unchanged",
                    inc.radios.len()
                ));
            }
            let suffix = format!(" ({} radios)", inc.radios.len());
            if !inc.headline.ends_with(&suffix) {
                // strip previous suffix if radio count grew
                if let Some(pos) = inc.headline.rfind(" (") {
                    if inc.headline.ends_with(" radios)") {
                        inc.headline.truncate(pos);
                    }
                }
                inc.headline.push_str(&suffix);
            }
            inc.dirty = true;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::{Confidence, Urgency};

    fn member(id: i64, radio: &str, family: Family, host_ms: u64) -> Member {
        Member {
            observation_id: id,
            host_ms,
            radio: radio.to_string(),
            sensor_id: format!("sensor-{radio}"),
            event_type: "test_observation".to_string(),
            family,
            urgency: Urgency::Yellow,
            confidence: Confidence::Low,
            headline: "test observation".to_string(),
        }
    }

    #[test]
    fn same_radio_observations_inside_window_share_incident() {
        let mut c = Correlator::new(15_000);
        c.add("session-a", member(1, "wifi", Family::WifiOther, 1_000));
        c.add("session-a", member(2, "wifi", Family::WifiCopycat, 2_000));
        assert_eq!(c.incidents().len(), 1);
        assert_eq!(c.incidents()[0].members, vec![1, 2]);
    }

    #[test]
    fn different_radios_are_not_merged_by_time_alone() {
        let mut c = Correlator::new(15_000);
        c.add("session-a", member(1, "wifi", Family::Generic, 1_000));
        c.add("session-a", member(2, "ble", Family::Generic, 1_100));
        assert_eq!(c.incidents().len(), 2);
        assert_eq!(c.incidents()[0].radios, vec!["wifi"]);
        assert_eq!(c.incidents()[1].radios, vec!["ble"]);
    }

    #[test]
    fn observations_from_different_sessions_never_share_incident() {
        let mut c = Correlator::new(15_000);
        c.add("session-a", member(1, "wifi", Family::WifiOther, 1_000));
        c.add("session-b", member(2, "wifi", Family::WifiOther, 1_100));
        assert_eq!(c.incidents().len(), 2);
    }

    #[test]
    fn same_radio_outside_window_starts_new_incident() {
        let mut c = Correlator::new(1_000);
        c.add("session-a", member(1, "wifi", Family::WifiOther, 1_000));
        c.add("session-a", member(2, "wifi", Family::WifiOther, 2_001));
        assert_eq!(c.incidents().len(), 2);
    }
}
