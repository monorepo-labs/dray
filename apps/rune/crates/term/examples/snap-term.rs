//! `./snap term`: each scene is what `fixtures/scenes.json` prints, unfocused.
//! A `--script` types, clicks and scrolls in it.

use std::collections::HashMap;
use std::sync::Arc;

use ui_base::rune::{El, el};
use ui_base::{App, snapshot};
use ui_term::{Engine, Theme};

#[derive(Default)]
struct Stage {
    engine: Option<Engine>,
    focused: bool,
}

fn show(app: &mut App, scene: &str) {
    let all: HashMap<String, String> =
        serde_json::from_str(include_str!("../fixtures/scenes.json")).expect("scenes are JSON");
    let engine = Engine::new(Arc::new(|said| println!("{said:?}")));
    ui_term::set_scale(2.0);
    engine.fit(SIZE.0, SIZE.1);
    engine.write(all[scene].as_bytes());
    app.part_mut::<Stage>().engine = Some(engine);
    app.stage(SIZE, pane);
}

/// As the terminal part has it: the pane holds the keyboard, the terminal draws.
fn pane(app: &App) -> El {
    let (Some(stage), theme) = (app.part::<Stage>(), Theme::of(app.look())) else {
        return el();
    };
    let Some(engine) = stage.engine.clone() else {
        return el();
    };
    let screen = engine.view(theme, stage.focused);
    el().key("pane")
        .w_full()
        .h_full()
        .focusable(true)
        .no_focus_ring()
        .on_focus_change(|app: &mut App, on, _| app.part_mut::<Stage>().focused = on)
        .on_key(move |_: &mut App, key, tx| engine.key(key, tx))
        .child(screen)
}

/// 80 by 16, and the scrollbar.
const SIZE: (f32, f32) = (574.0, 304.0);

macro_rules! scenes {
    ($($name:literal)*) => { &[$(($name, |app| show(app, $name))),*] };
}

fn main() {
    snapshot::run(scenes!(
        "ansi" "styles" "boxes" "wide" "shell" "exited" "attach-error" "scrollback" "bar"
        "underline-cursor"
    ));
}
