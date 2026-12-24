//! Quitting is asked about in the app first (`quit.rs`, `launchd::stop`).

use rune::{QuitReason, QuitResponse, Tx};
use serde_json::{Value, json};
use ui_base::{Action, App, Work};

use crate::{State, server};

/// The window's close button, ⌘Q, the menus. Logging out and an update's own
/// restart go straight through.
pub fn asked(app: &mut App, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
    if matches!(reason, QuitReason::SessionEnd | QuitReason::Update) || request(app, tx) {
        QuitResponse::Quit
    } else {
        QuitResponse::Defer
    }
}

/// Whether to quit now. A second request while the first is unanswered does:
/// with every way out intercepted, a dialog that never drew would leave the app
/// unquittable. So does a first one nobody took.
fn request(app: &mut App, tx: &mut Tx) -> bool {
    if std::mem::replace(&mut app.part_mut::<State>().quit_asked, true) {
        return true;
    }
    !app.offer(&Action::Quit, tx)
}

/// `confirm_quit`. Sessions run in the server and outlive the app unless
/// `stopSessions` stops it too.
pub fn confirm(args: &Value, app: &App) -> Work {
    let stop = args["stopSessions"] == true && app.handle().is_some();
    let handle = app.handle();
    Box::new(move || {
        if stop && let Err(e) = server::stop() {
            log::warn!("could not stop the server: {e}");
        }
        if let Some(handle) = handle {
            handle.quit();
        }
        Ok(json!(null))
    })
}

/// `dismiss_quit`, so the next ⌘Q asks again.
pub fn dismiss(app: &mut App) -> Work {
    app.part_mut::<State>().quit_asked = false;
    Box::new(|| Ok(json!(null)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Desktop;
    use ui_base::Part;

    #[derive(Default)]
    struct Asked(u32);

    /// Stands in for the dialog.
    struct Dialog;

    impl Part for Dialog {
        fn id(&self) -> &'static str {
            "dialog"
        }

        fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
            let quit = *action == Action::Quit;
            app.part_mut::<Asked>().0 += quit as u32;
            quit
        }
    }

    fn ask(app: &mut App, reason: QuitReason) -> bool {
        matches!(asked(app, reason, &mut Tx::default()), QuitResponse::Quit)
    }

    #[test]
    fn a_quit_is_asked_about_and_a_second_one_goes_through() {
        let mut app = App::with_parts(&[&Dialog, &Desktop]);
        assert!(!ask(&mut app, QuitReason::User));
        assert!(ask(&mut app, QuitReason::User), "unanswered");
        assert_eq!(app.part::<Asked>().unwrap().0, 1);
    }

    #[test]
    fn cancelling_asks_again_next_time() {
        let mut app = App::with_parts(&[&Dialog, &Desktop]);
        for _ in 0..3 {
            assert!(!ask(&mut app, QuitReason::User));
            app.call("dismiss_quit", json!({}), |_, reply, _| assert!(reply.is_ok()));
        }
    }

    #[test]
    fn with_nobody_to_ask_it_quits() {
        assert!(ask(&mut App::with_parts(&[&Desktop]), QuitReason::User));
    }

    #[test]
    fn a_logout_is_never_held_up() {
        let mut app = App::with_parts(&[&Dialog, &Desktop]);
        assert!(ask(&mut app, QuitReason::SessionEnd));
        assert!(app.part::<Asked>().is_none());
    }
}
