//! Pocket alert pattern engine (#5).
//!
//! Turns a classified observation/incident into a structured alert action:
//! vibration steps, LED pattern, LCD banner behavior, and an optional local
//! phone-notification payload. The hardware driver is a stub that records actions;
//! nothing here transmits on any radio.

use crate::acquisition::{Confidence, Urgency};
use crate::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    QuietTravel,
    Balanced,
    AggressiveField,
}

impl Profile {
    pub fn parse(s: &str) -> Option<Profile> {
        match s {
            "quiet_travel" | "quiet" => Some(Profile::QuietTravel),
            "balanced" => Some(Profile::Balanced),
            "aggressive_field" | "aggressive" => Some(Profile::AggressiveField),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::QuietTravel => "quiet_travel",
            Profile::Balanced => "balanced",
            Profile::AggressiveField => "aggressive_field",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HapticStep {
    pub kind: StepKind,
    pub ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub haptic: Vec<HapticStep>,
    pub led: &'static str,
    pub lcd: &'static str,
}

fn on(ms: u32) -> HapticStep {
    HapticStep { kind: StepKind::On, ms }
}
fn off(ms: u32) -> HapticStep {
    HapticStep { kind: StepKind::Off, ms }
}

/// Base pattern for an urgency level, before profile/stealth/quiet-hours rules.
pub fn base_pattern(urgency: Urgency, profile: Profile) -> Pattern {
    match urgency {
        Urgency::Green => Pattern { haptic: vec![], led: "steady_dim_green", lcd: "status_dot" },
        Urgency::Yellow => {
            if profile == Profile::AggressiveField {
                Pattern { haptic: vec![on(60)], led: "soft_amber_blink", lcd: "banner" }
            } else {
                Pattern { haptic: vec![], led: "soft_amber_blink", lcd: "banner" }
            }
        }
        Urgency::Orange => Pattern {
            haptic: vec![on(120), off(90), on(120)],
            led: "amber_strobe",
            lcd: "banner",
        },
        Urgency::Red => Pattern {
            haptic: vec![on(220), off(80), on(220), off(80), on(300)],
            led: "red_pulse",
            lcd: "banner",
        },
    }
}

#[derive(Clone, Debug)]
pub struct AlertConfig {
    pub profile: Profile,
    pub stealth: bool,
    /// Quiet hours as minutes from local midnight, inclusive start, exclusive end. None = off.
    pub quiet_hours: Option<(u16, u16)>,
    pub cooldown_ms: u64,
    /// Optional local phone notification payloads. Off by default. Never uses cloud credentials.
    pub phone_notifications: bool,
}

impl Default for AlertConfig {
    fn default() -> Self {
        AlertConfig {
            profile: Profile::Balanced,
            stealth: false,
            quiet_hours: None,
            cooldown_ms: 30_000,
            phone_notifications: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AlertInput {
    pub key: String,
    pub incident_id: Option<i64>,
    pub observation_id: Option<i64>,
    pub host_ms: u64,
    pub local_minute: u16,
    pub urgency: Urgency,
    pub confidence: Confidence,
    pub headline: String,
}

#[derive(Clone, Debug)]
pub struct AlertAction {
    pub key: String,
    pub incident_id: Option<i64>,
    pub observation_id: Option<i64>,
    pub host_ms: u64,
    pub urgency: Urgency,
    pub confidence: Confidence,
    pub headline: String,
    pub profile: Profile,
    pub haptic: Vec<HapticStep>,
    pub led: String,
    pub lcd: String,
    pub delivered: bool,
    pub suppressed_reason: Option<String>,
    pub phone_payload: Option<Json>,
    pub acknowledged: bool,
}

impl AlertAction {
    pub fn haptic_text(&self) -> String {
        if self.haptic.is_empty() {
            return "none".to_string();
        }
        self.haptic
            .iter()
            .map(|s| format!("{} {} ms", if s.kind == StepKind::On { "ON" } else { "OFF" }, s.ms))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn to_json(&self) -> Json {
        let haptic = self
            .haptic
            .iter()
            .map(|s| {
                Json::obj(vec![
                    ("state", Json::str(if s.kind == StepKind::On { "on" } else { "off" })),
                    ("ms", Json::uint(s.ms as u64)),
                ])
            })
            .collect();
        Json::obj(vec![
            ("key", Json::str(self.key.clone())),
            ("incident_id", self.incident_id.map(Json::int).unwrap_or(Json::Null)),
            ("observation_id", self.observation_id.map(Json::int).unwrap_or(Json::Null)),
            ("host_ms", Json::uint(self.host_ms)),
            ("urgency", Json::str(self.urgency.as_str())),
            ("confidence", Json::str(self.confidence.as_str())),
            ("headline", Json::str(self.headline.clone())),
            ("profile", Json::str(self.profile.as_str())),
            ("haptic", Json::Arr(haptic)),
            ("led", Json::str(self.led.clone())),
            ("lcd", Json::str(self.lcd.clone())),
            ("delivered", Json::Bool(self.delivered)),
            ("suppressed_reason", self.suppressed_reason.clone().map(Json::Str).unwrap_or(Json::Null)),
            ("acknowledged", Json::Bool(self.acknowledged)),
            ("phone_notification", self.phone_payload.clone().unwrap_or(Json::Null)),
        ])
    }
}

/// Stub driver: records actions that would be sent to the motor, LED, and LCD.
#[derive(Default)]
pub struct StubDriver {
    pub log: Vec<AlertAction>,
}

impl StubDriver {
    pub fn drive(&mut self, action: &AlertAction) {
        self.log.push(action.clone());
    }
}

struct LastFire {
    host_ms: u64,
    urgency: Urgency,
}

pub struct AlertEngine {
    pub config: AlertConfig,
    last: Vec<(String, LastFire)>,
    /// Incident/observation keys acknowledged by the 5s+ button hold.
    acked: Vec<String>,
    pub banner_silenced: bool,
    pub driver: StubDriver,
    pub history: Vec<AlertAction>,
}

impl AlertEngine {
    pub fn new(config: AlertConfig) -> Self {
        AlertEngine {
            config,
            last: Vec::new(),
            acked: Vec::new(),
            banner_silenced: false,
            driver: StubDriver::default(),
            history: Vec::new(),
        }
    }

    fn in_quiet_hours(&self, minute: u16) -> bool {
        match self.config.quiet_hours {
            None => false,
            Some((start, end)) if start == end => false,
            Some((start, end)) if start < end => minute >= start && minute < end,
            Some((start, end)) => minute >= start || minute < end,
        }
    }

    /// 5s+ button hold: acknowledge the current banner. Silences it without
    /// dropping any logs. Future repeats of the same key stay silent unless the
    /// urgency escalates.
    pub fn acknowledge(&mut self, key: &str) {
        if !self.acked.iter().any(|k| k == key) {
            self.acked.push(key.to_string());
        }
        self.banner_silenced = true;
        for a in self.history.iter_mut().rev() {
            if a.key == key {
                a.acknowledged = true;
                break;
            }
        }
    }

    pub fn evaluate(&mut self, input: AlertInput) -> AlertAction {
        let mut pattern = base_pattern(input.urgency, self.config.profile);
        let mut suppressed: Option<String> = None;

        // Profile rules.
        match self.config.profile {
            Profile::QuietTravel => {
                if input.urgency <= Urgency::Yellow {
                    pattern.haptic.clear();
                    pattern.led = "steady_dim_green";
                }
                if input.urgency == Urgency::Orange {
                    // Softer: keep the double pulse but do not strobe.
                    pattern.led = "soft_amber_blink";
                }
            }
            Profile::Balanced => {}
            Profile::AggressiveField => {}
        }

        // Cooldown / dedup: same key within cooldown does not buzz again,
        // unless urgency escalated.
        if let Some((_, last)) = self.last.iter().find(|(k, _)| k == &input.key) {
            let elapsed = input.host_ms.saturating_sub(last.host_ms);
            if elapsed < self.config.cooldown_ms && input.urgency <= last.urgency {
                suppressed = Some("cooldown".into());
            }
        }

        // Acknowledge: silenced until escalation.
        if suppressed.is_none() && self.acked.iter().any(|k| k == &input.key) {
            let escalated = self
                .last
                .iter()
                .find(|(k, _)| k == &input.key)
                .map(|(_, l)| input.urgency > l.urgency)
                .unwrap_or(false);
            if !escalated {
                suppressed = Some("acknowledged".into());
            } else {
                self.acked.retain(|k| k != &input.key);
            }
        }

        // Quiet hours: silence vibration; keep a visual cue unless stealth.
        let quiet = self.in_quiet_hours(input.local_minute);
        if quiet {
            pattern.haptic.clear();
        }

        // Stealth: screen stays dark, haptic only.
        if self.config.stealth {
            pattern.led = "off";
            pattern.lcd = "dark";
        }

        if input.urgency == Urgency::Green {
            pattern.haptic.clear();
            suppressed = Some(suppressed.unwrap_or_else(|| "green_no_alert".into()));
        }

        let delivered = suppressed.is_none();
        if !delivered {
            pattern.haptic.clear();
            if suppressed.as_deref() == Some("cooldown") || suppressed.as_deref() == Some("acknowledged") {
                // Keep the banner state but do not re-fire outputs.
                if self.config.stealth {
                    pattern.led = "off";
                }
            }
        }

        if delivered {
            if let Some(slot) = self.last.iter_mut().find(|(k, _)| k == &input.key) {
                slot.1 = LastFire { host_ms: input.host_ms, urgency: input.urgency };
            } else {
                self.last.push((input.key.clone(), LastFire { host_ms: input.host_ms, urgency: input.urgency }));
            }
            self.banner_silenced = false;
        }

        let phone_payload = if self.config.phone_notifications && delivered && input.urgency >= Urgency::Orange {
            Some(Json::obj(vec![
                ("type", Json::str("krestel.local_alert")),
                ("transport", Json::str("local_only")),
                ("title", Json::str(input.headline.clone())),
                ("urgency", Json::str(input.urgency.label())),
                ("confidence", Json::str(input.confidence.label())),
                ("host_ms", Json::uint(input.host_ms)),
                ("body", Json::str(format!("{} urgency, {} confidence", input.urgency.label(), input.confidence.label()))),
            ]))
        } else {
            None
        };

        let action = AlertAction {
            key: input.key,
            incident_id: input.incident_id,
            observation_id: input.observation_id,
            host_ms: input.host_ms,
            urgency: input.urgency,
            confidence: input.confidence,
            headline: input.headline,
            profile: self.config.profile,
            haptic: pattern.haptic,
            led: pattern.led.to_string(),
            lcd: pattern.lcd.to_string(),
            delivered,
            suppressed_reason: suppressed,
            phone_payload,
            acknowledged: false,
        };
        self.driver.drive(&action);
        self.history.push(action.clone());
        action
    }
}
