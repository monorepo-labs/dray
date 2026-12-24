use serde_json::{Value, json};
use ui_base::App;

const KEY: &str = "ade.breakReminder";

/// Minutes of use between breaks that Settings offers.
pub const INTERVALS: [u32; 4] = [30, 45, 60, 90];

/// `off` names the break cards the reader turned off, so a card added later
/// shows up without them having to find it.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakSettings {
    pub on: bool,
    pub minutes: u32,
    pub off: Vec<String>,
}

impl Default for BreakSettings {
    fn default() -> Self {
        BreakSettings {
            on: true,
            minutes: 60,
            off: vec!["Pull-ups".into(), "Push-ups".into()],
        }
    }
}

impl BreakSettings {
    /// What the reader chose, with anything missing or odd at its default.
    pub fn read(app: &App) -> BreakSettings {
        app.prefs.get(KEY).map(coerce).unwrap_or_default()
    }

    /// Saves them. The break clock starts again where `on` or `minutes` moved.
    pub fn save(&self, app: &mut App) {
        app.prefs
            .set(KEY, json!({ "on": self.on, "minutes": self.minutes, "off": self.off }));
    }

    /// Whether a break can open on the card of this name.
    pub fn has(&self, card: &str) -> bool {
        !self.off.iter().any(|off| off == card)
    }
}

fn coerce(raw: &Value) -> BreakSettings {
    let rest = BreakSettings::default();
    let minutes = raw.get("minutes").and_then(Value::as_f64);
    BreakSettings {
        on: raw.get("on").and_then(Value::as_bool).unwrap_or(rest.on),
        minutes: INTERVALS
            .into_iter()
            .find(|m| minutes == Some(f64::from(*m)))
            .unwrap_or(rest.minutes),
        off: match raw.get("off").and_then(Value::as_array) {
            Some(off) => off.iter().filter_map(Value::as_str).map(String::from).collect(),
            None => rest.off,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_values_fall_back_one_by_one() {
        let rest = BreakSettings::default();
        assert_eq!(coerce(&json!(null)), rest);
        assert_eq!(coerce(&json!({ "on": "yes", "minutes": 20, "off": 3 })), rest);
        let kept = coerce(&json!({ "on": false, "minutes": 45, "off": ["Walk", 7] }));
        assert_eq!((kept.on, kept.minutes), (false, 45));
        assert_eq!(kept.off, ["Walk"]);
    }

    #[test]
    fn a_save_reads_back() {
        let mut app = App::bare();
        let mine = BreakSettings {
            on: true,
            minutes: 90,
            off: vec![],
        };
        mine.save(&mut app);
        assert_eq!(BreakSettings::read(&app), mine);
        assert!(mine.has("Pull-ups"));
    }
}
