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
        // Same session is required by caller. Related if same radio, same family,
        // or different radios close in time (cross-radio story). Temporal closeness
        // is already enforced by the window, so cross-radio observations inside the
        // window are treated as related context.
        inc.radios.iter().any(|r| r == &m.radio) || inc.family == m.family || !inc.radios.is_empty()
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
