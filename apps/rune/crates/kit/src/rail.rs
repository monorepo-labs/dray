//! `RailPop.tsx`: a floating card's place while the sidebar is the icon rail.
//!
//! Pinned bottom-left the card would sit over the chat, since the rail is
//! narrower than any card, so it becomes a button at the rail's foot that opens
//! the card beside it.

use std::rc::Rc;

use rune::{Align, Curve, Easing, El, HasPopup, Side, Transition, Tx, col};

use crate::Layer;
use crate::menu::passing;

/// The button at the rail's foot, named by a tooltip on its right. A press on it
/// toggles the card.
pub fn rail_trigger(trigger: El, label: &str, open: bool) -> El {
    trigger
        .help(label)
        .help_side(Side::Right)
        .has_popup(HasPopup::Dialog)
        .expanded(open)
        .press_on_return()
}

/// The card, beside the button keyed `trigger` and level with its foot. It brings
/// its own frame, takes focus, and closes on Escape, on a press anywhere else,
/// which still lands on what it hit, or as focus goes elsewhere.
pub fn rail_pop<S: 'static>(layer: &mut Layer, trigger: &str, card: El, close: impl Fn(&mut S, &mut Tx) + 'static) {
    let (key, close) = (format!("{trigger}/pop"), Rc::new(close));
    let (button, left) = (trigger.to_owned(), close.clone());
    let pop = col()
        .key(key.clone())
        .role("dialog")
        .focus_return(trigger)
        .anchored_fit(trigger, Side::Right, Align::End, 8.0)
        .anchored_margin(0.0)
        .transition(Transition::opacity())
        .transition_motion(Curve::tween(0.15, Easing::EASE), Curve::tween(0.15, Easing::EASE))
        .on_focus_within_change(move |s: &mut S, within, tx: &mut Tx| {
            if within || tx.focused().is_none() || tx.focus_within(&button) {
                return tx.live_only();
            }
            left(s, tx);
        })
        .child(card);
    layer.push(passing(pop, &key, None, trigger.to_owned(), close));
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, el};

    use super::*;

    #[derive(Default)]
    struct App {
        open: bool,
        under: usize,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let mut layer = Layer::new();
        if s.open {
            let install = el().key("install").role("button").focusable(true).size(80.0, 24.0);
            rail_pop(
                &mut layer,
                "rail",
                col().padding(8.0).child(install),
                |s: &mut App, _| s.open = false,
            );
        }
        let trigger = el()
            .key("rail")
            .role("button")
            .focusable(true)
            .size(28.0, 28.0)
            .on_press(|s: &mut App, _: &mut Tx| s.open = !s.open);
        let under = el()
            .key("under")
            .role("button")
            .focusable(true)
            .absolute(300.0, 200.0)
            .size(80.0, 24.0)
            .on_press(|s: &mut App, _: &mut Tx| s.under += 1);
        col()
            .w_full()
            .h_full()
            .child(rail_trigger(trigger, "Update ready", s.open))
            .child(under)
            .children(layer)
    }

    fn app() -> Runtime<App> {
        let mut rt = Runtime::new(App::default(), view, (400.0, 300.0), Env::new(true, 1.0));
        wait(&mut rt);
        rt
    }

    fn wait(rt: &mut Runtime<App>) {
        for _ in 0..15 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn click(rt: &mut Runtime<App>, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        wait(rt);
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        let mods = Mods::default();
        rt.key(KeyEvent { key, mods });
        wait(rt);
    }

    fn focused(rt: &Runtime<App>) -> Option<String> {
        rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
    }

    #[test]
    fn it_takes_focus_and_gives_it_back() {
        let mut rt = app();
        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Enter);
        assert!(rt.state.open);
        assert_eq!(focused(&rt).as_deref(), Some("install"));
        press(&mut rt, Key::Escape);
        assert!(!rt.state.open);
        assert_eq!(focused(&rt).as_deref(), Some("rail"));
    }

    #[test]
    fn a_press_elsewhere_shuts_it_and_lands_and_the_button_toggles_it() {
        let mut rt = app();
        click(&mut rt, 14.0, 14.0);
        assert!(rt.state.open);
        click(&mut rt, 340.0, 212.0);
        assert_eq!((rt.state.open, rt.state.under), (false, 1));
        click(&mut rt, 14.0, 14.0);
        assert!(rt.state.open);
        click(&mut rt, 14.0, 14.0);
        assert!(!rt.state.open);
    }

    #[test]
    fn it_shuts_as_focus_goes_elsewhere() {
        let mut rt = app();
        click(&mut rt, 14.0, 14.0);
        rt.update(|_, tx| tx.focus("under", true));
        wait(&mut rt);
        assert!(!rt.state.open);
    }
}
