//! The picker's keyboard, which `role="radiogroup"` promises (`useRovingGroup`).

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use ui_theme::{Mode, Palette, Theme, swatches};

struct Picked {
    palette: Palette,
    times: usize,
}

fn view(s: &Picked, _: &mut Cx<Picked>) -> El {
    let look = Theme::new(s.palette, true, false);
    swatches(&look, Mode::Dark, true, false, |s: &mut Picked, palette, _| {
        s.palette = palette;
        s.times += 1;
    })
    .key("themes")
}

fn picker(palette: Palette) -> Runtime<Picked> {
    let start = Picked { palette, times: 0 };
    let mut rt = Runtime::new(start, view, (600.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Picked>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

fn focused(rt: &Runtime<Picked>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

#[test]
fn tab_stops_once_and_on_the_picked_theme() {
    let mut rt = picker(Palette::Cobalt2);
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some("cobalt2"));
    press(&mut rt, Key::Tab);
    assert_ne!(focused(&rt).as_deref(), Some("one-dark-pro"));
    assert_eq!(rt.state.times, 0);
}

#[test]
fn arrows_home_and_end_move_and_pick_at_once() {
    let mut rt = picker(Palette::Gruvbox);
    press(&mut rt, Key::Tab);
    for (key, to) in [
        (Key::Right, Palette::Default),
        (Key::Left, Palette::Gruvbox),
        (Key::Home, Palette::Default),
        (Key::Down, Palette::Catppuccin),
        (Key::Up, Palette::Default),
        (Key::End, Palette::Gruvbox),
    ] {
        press(&mut rt, key.clone());
        assert_eq!(rt.state.palette, to, "{key:?}");
        assert_eq!(focused(&rt).as_deref(), Some(to.id()), "{key:?}");
    }
}

#[test]
fn a_click_picks() {
    let mut rt = picker(Palette::Default);
    rt.click("one-dark-pro");
    rt.frame(0.0);
    assert_eq!(rt.state.palette, Palette::OneDarkPro);
}

#[test]
fn arrows_step_from_the_pick_and_not_from_the_focus() {
    let mut rt = picker(Palette::Default);
    press(&mut rt, Key::Tab);
    rt.update(|s, _| s.palette = Palette::Catppuccin);
    rt.frame(0.0);
    assert_eq!(focused(&rt).as_deref(), Some("default"));
    press(&mut rt, Key::Right);
    assert_eq!(rt.state.palette, Palette::Cobalt2);
    assert_eq!(focused(&rt).as_deref(), Some("cobalt2"));
}
