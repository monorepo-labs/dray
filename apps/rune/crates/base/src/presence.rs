use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::Tx;
use serde_json::{Value, json};

use crate::App;

const ASK: Duration = Duration::from_millis(1_500);

impl App {
    /// Whether a reader on another client of this chat's server, a phone say,
    /// has it on screen now. The desktop then holds its own banner, island pill
    /// and sound.
    ///
    /// Anything but a quick yes is no: an older server answers `unknown
    /// command`, and an alert lost to a slow link is worse than one the phone
    /// also shows.
    pub fn viewed_elsewhere(&mut self, session: &str, land: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static) {
        let first = Arc::new(Mutex::new(Some(land)));
        if let Some(handle) = self.handle() {
            let first = first.clone();
            std::thread::spawn(move || {
                std::thread::sleep(ASK);
                if let Some(land) = take(&first) {
                    handle.update(move |app, tx| land(app, false, tx));
                }
            });
        }
        self.call(
            "viewed_elsewhere",
            json!({ "sessionId": session }),
            move |app, reply, tx| {
                if let Some(land) = take(&first) {
                    land(app, reply == Ok(Value::Bool(true)), tx);
                }
            },
        );
    }
}

/// The answer's one taker: the reply, or the clock.
fn take<T>(first: &Mutex<Option<T>>) -> Option<T> {
    first.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(answers: &[(&str, Value)]) -> bool {
        let mut app = App::bare();
        app.answers(answers);
        app.viewed_elsewhere("s", |app, held, _| app.prefs.set("held", held));
        app.prefs.bool("held").expect("it always answers")
    }

    #[test]
    fn only_a_plain_yes_holds_an_alert() {
        assert!(asked(&[("viewed_elsewhere", json!(true))]));
        assert!(!asked(&[("viewed_elsewhere", json!(false))]));
        assert!(!asked(&[("viewed_elsewhere", json!("yes"))]));
        assert!(!asked(&[]), "an older server does not know the command");
    }
}
