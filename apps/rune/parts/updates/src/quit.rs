//! Confirms every quit (`QuitDialog.tsx`). It asks whatever is running: a
//! question that comes only sometimes is one nobody builds a habit around.

use rune::{Color, Tx, row};
use ui_base::kit::{Button, Dialog, Size, Variant};
use ui_base::{App, Cover, json, type_};

/// Whether the question is on screen, unanswered.
#[derive(Default)]
struct Asking(bool);

/// Puts the question up. False where a page covers the app, over the sign-in gate
/// and onboarding: nothing would draw it, and no session can be running yet.
pub fn ask(app: &mut App) -> bool {
    let ask = app.cover() <= Some(Cover::Veil);
    app.part_mut::<Asking>().0 = ask;
    ask
}

/// Any answer but quitting. Left unsaid, the next quit would read as the second
/// half of an unanswered pair and go through unasked.
fn dismiss(app: &mut App) {
    app.part_mut::<Asking>().0 = false;
    app.call("dismiss_quit", json!({}), |_, _, _| {});
}

/// Quits, leaving the server and its sessions running unless `stop_sessions`.
fn confirm(app: &mut App, stop_sessions: bool) {
    app.part_mut::<Asking>().0 = false;
    app.call("confirm_quit", json!({ "stopSessions": stop_sessions }), |_, _, _| {});
}

/// Floats the question while it is open.
pub fn dialog(app: &App) {
    if !app.part::<Asking>().is_some_and(|q| q.0) {
        return;
    }
    let look = app.look();
    let button = |key: &str, label: &str| {
        Button::new(key)
            .label(label)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
    };
    // Stopping every session is the rare choice, so it is quiet and across the
    // footer from the other two.
    let completely = button("quit/completely", "Quit completely")
        .variant(Variant::Ghost)
        .muted()
        .ink(look.c.destructive)
        .build(look)
        .px(2.0)
        .hover_fill(Color::TRANSPARENT)
        .on_press(|app: &mut App| confirm(app, true));
    let cancel = button("quit/cancel", "Cancel")
        .variant(Variant::Outline)
        .build(look)
        .on_press(|app: &mut App| dismiss(app));
    // Focused, so the quit shortcut and then Enter is the whole of the common case.
    let quit = button("quit/quit", "Quit")
        .build(look)
        .autofocus()
        .on_press(|app: &mut App| confirm(app, false));
    let footer = row()
        .w_full()
        .justify_between()
        .child(completely)
        .child(row().gap(8.0).child(cancel).child(quit));
    let dialog = Dialog::alert("quit", "Quit Dray?")
        .description("Sessions keep running in the background. Quit completely stops them too.")
        .footer([footer]);
    app.float(|layer| dialog.build(look, layer, |app: &mut App, _: &mut Tx| dismiss(app)));
}

#[cfg(test)]
mod tests {
    use ui_base::{Action, Part, Value, Work};

    use super::*;
    use crate::Updates;

    /// Stands in for `desktop`, which answers the two commands, and for the gate.
    #[derive(Default)]
    struct Said {
        calls: Vec<String>,
        cover: Option<Cover>,
    }

    struct Desktop;

    impl Part for Desktop {
        fn id(&self) -> &'static str {
            "desktop"
        }

        fn cover(&self, app: &App) -> Option<Cover> {
            app.part::<Said>()?.cover
        }

        fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
            let said = match cmd {
                "dismiss_quit" => cmd.to_string(),
                "confirm_quit" => format!("{cmd} {}", args["stopSessions"]),
                _ => return None,
            };
            app.part_mut::<Said>().calls.push(said);
            Some(Box::new(|| Ok(json!(null))))
        }
    }

    fn quit(app: &mut App) -> bool {
        app.offer(&Action::Quit, &mut Tx::default())
    }

    fn calls(app: &App) -> &[String] {
        app.part::<Said>().map_or(&[], |s| &s.calls)
    }

    #[test]
    fn a_dismissed_question_is_said_to_be_and_asked_again() {
        let mut app = App::with_parts(&[&Updates, &Desktop]);
        assert!(quit(&mut app));
        assert!(app.part::<Asking>().unwrap().0);
        dismiss(&mut app);
        assert!(!app.part::<Asking>().unwrap().0);
        assert_eq!(calls(&app), ["dismiss_quit"]);
        assert!(quit(&mut app));
    }

    #[test]
    fn a_screen_with_no_sessions_behind_it_quits_at_once() {
        let mut app = App::with_parts(&[&Updates, &Desktop]);
        app.part_mut::<Said>().cover = Some(Cover::Instead);
        assert!(!quit(&mut app));
        assert!(!app.part::<Asking>().unwrap().0);
        app.part_mut::<Said>().cover = None;
        assert!(quit(&mut app));
    }

    #[test]
    fn a_break_does_not_let_a_quit_through_unasked() {
        let mut app = App::with_parts(&[&Updates, &Desktop]);
        app.part_mut::<Said>().cover = Some(Cover::Veil);
        assert!(quit(&mut app));
        assert!(app.part::<Asking>().unwrap().0);
    }
}
