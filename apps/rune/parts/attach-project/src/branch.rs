//! `BranchSwitchDialog.tsx`: a branch was picked over uncommitted files.
//!
//! Neither answer is safe enough to take for the reader: bringing the files
//! fails where one differs across branches, and stashing hides work they can
//! see. Drawn over the picker, where their pointer already is.

use rune::{Align, El, Key, KeyEvent, Mods, Side, Span, Transition, Tx, col, text};
use ui_base::kit::{ANIMATE, At, Button, SHADOW_LG, Size, Variant, headless::Dismiss, shadows};
use ui_base::{Action, App, radius, type_};

/// The popover's own name in [`App::menu`], so the picker under it can tell.
pub const MENU: &str = "branch-switch";

#[derive(Default)]
pub struct Switch {
    pub target: String,
    pub dirty: u32,
}

pub fn ask(app: &mut App, branch: &str, dirty: u32, over: &str) {
    *app.part_mut::<Switch>() = Switch {
        target: branch.into(),
        dirty,
    };
    app.open_menu(MENU, At::Key(over.into(), Side::Top));
}

fn answer(app: &mut App, stash: bool, tx: &mut Tx) {
    app.menu = None;
    let branch = app.part_mut::<Switch>().target.clone();
    app.act(Action::SwitchBranch { branch, stash }, tx);
}

fn cancel(app: &mut App, _: &mut Tx) {
    app.menu = None;
}

/// It opens without the focus, so the next Tab goes to its first answer,
/// wherever on the page it is pressed.
pub fn tab_in(app: &App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let tab = key.key == Key::Tab && key.mods == Mods::NONE;
    let enters = tab && app.menu(MENU).is_some() && !tx.focus_within(MENU);
    if enters {
        tx.focus(format!("{MENU}/stash"), true);
    }
    enters
}

pub fn float(app: &App) {
    let Some(At::Key(over, side)) = app.menu(MENU).map(|m| &m.at) else {
        return;
    };
    let Some(ask) = app.part::<Switch>() else { return };
    let look = app.look();
    let (ink, muted) = (look.var("--popover-foreground"), look.c.muted_foreground);
    // One line, `bright` of it in full ink.
    let line = |before: &str, bright: &str, after: &str| {
        text(format!("{before}{bright}{after}"))
            .font(type_::UI)
            .color(muted)
            .spans([Span::new(before.len(), before.len() + bright.len()).color(look.c.foreground)])
            .selectable(true)
            .wrap()
    };
    let button = |key: &str, label: &str, variant| {
        let b = Button::new(format!("{MENU}/{key}"))
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .font(type_::medium(type_::UI));
        if key == "cancel" { b.muted() } else { b }.build(look).w_full()
    };
    let Switch { target, dirty } = ask;
    let files = if *dirty == 1 { "file" } else { "files" };
    let surface: El = shadows(col(), SHADOW_LG)
        .key(MENU)
        .role("dialog")
        .label(format!("{dirty} uncommitted {files}"))
        .w(288.0)
        .gap(12.0)
        // `p-3` and its border.
        .padding(13.0)
        .radius(radius::XL)
        .border(1.0, look.c.border)
        .fill(look.c.popover)
        .child(
            col()
                .gap(2.0)
                .child(
                    text(format!("{dirty} uncommitted {files}"))
                        .font(type_::medium(type_::UI))
                        .color(ink)
                        .wrap(),
                )
                .child(line("Switching to ", target, ".")),
        )
        .child(
            col()
                .gap(4.0)
                .child(line("", "Bring", &format!(" — they move to {target} with you")))
                .child(line("", "Stash", " — they stay here, saved for later")),
        )
        .child(
            col()
                .gap(6.0)
                .child(
                    button("stash", "Stash changes", Variant::Default)
                        .on_press(|app: &mut App, tx: &mut Tx| answer(app, true, tx)),
                )
                .child(
                    button("bring", "Bring changes", Variant::Outline)
                        .on_press(|app: &mut App, tx: &mut Tx| answer(app, false, tx)),
                )
                .child(button("cancel", "Cancel", Variant::Ghost).on_press(cancel)),
        );
    app.float(|layer| {
        // Not a modal: it takes no focus and traps none.
        let surface = Dismiss::non_modal_tx(format!("{MENU}/scrim"), cancel).mount_anchored(surface, over, layer);
        layer.push(
            surface
                .anchored(over.clone(), *side, Align::Start, 8.0)
                .anchored_margin(0.0)
                .transition(Transition::scale(0.95).springs(ANIMATE)),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Heard, app};

    fn asked() -> App {
        let mut app = app();
        let action = Action::AskSwitch {
            branch: "next".into(),
            dirty: 2,
            over: "branch".into(),
        };
        app.act(action, &mut Tx::default());
        assert!(app.menu(MENU).is_some());
        app
    }

    #[test]
    fn both_answers_switch_and_differ_only_in_the_stash() {
        for stash in [true, false] {
            let mut app = asked();
            answer(&mut app, stash, &mut Tx::default());
            assert!(app.menu.is_none());
            let branch = "next".into();
            assert_eq!(app.part_mut::<Heard>().0, [Action::SwitchBranch { branch, stash }]);
        }
    }

    #[test]
    fn cancel_switches_nothing() {
        let mut app = asked();
        cancel(&mut app, &mut Tx::default());
        assert!(app.menu.is_none() && app.part_mut::<Heard>().0.is_empty());
    }

    #[test]
    fn tab_goes_to_the_answers_and_the_page_keeps_the_focus_until_then() {
        let mut app = asked();
        app.stage((800.0, 600.0), |_| {
            let button = |key: &'static str| rune::el().key(key).size(80.0, 24.0).role("button").focusable(true);
            col().w_full().h_full().child(button("branch")).child(button("after"))
        });
        let mut rt = ui_base::snapshot::headless(app);
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("branch", true));
        rt.frame(0.1);
        let on = |rt: &rune::Runtime<App>| rt.elements().into_iter().find(|e| e.focused)?.key;
        assert_eq!(on(&rt).as_deref(), Some("branch"));
        for next in ["stash", "bring", "cancel"] {
            rt.key(Key::Tab.into());
            rt.frame(0.1);
            assert_eq!(on(&rt), Some(format!("{MENU}/{next}")));
        }
        rt.key(Key::Escape.into());
        rt.frame(0.1);
        assert!(rt.state.menu.is_none());
    }
}
