//! Draws a part on its own, with no window and no server.
//!
//! A part's `examples/snap.rs` is `ui_base::snapshot::run(SCENES)`; `./snap
//! <part>` builds it and writes a PNG per scene. Rune's own flags all work:
//! `--list-scenes`, `--script`, `--tree`, `--strip`, `--video`.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{App as Host, El};
use serde_json::Value;
use ui_wire::{Reply, Wire};

use crate::{App, Part};

/// A name, and what puts the app in the state to draw.
pub type Scene = (&'static str, fn(&mut App));

/// Runs Rune's snapshot tool over `scenes`. `DRAY_UI_MODE=light` and
/// `DRAY_UI_THEME=gruvbox` draw them in another look.
pub fn run(scenes: &'static [Scene]) {
    let init = || {
        let mut app = App::bare();
        if let Ok(mode) = std::env::var("DRAY_UI_MODE") {
            app.prefs.set("ade.mode", mode);
        }
        if let Some(p) = std::env::var("DRAY_UI_THEME")
            .ok()
            .and_then(|id| ui_theme::Palette::from_id(&id))
        {
            app.set_palette(p);
        }
        app
    };
    let spec = crate::window::spec(init);
    Host::new(rune::AppSpec { scenes, ..spec }).run();
}

impl App {
    /// Draws `view` alone, `size` points, where the window would be. The PNG is cut to it.
    pub fn stage(&mut self, size: (f32, f32), view: fn(&App) -> El) {
        self.stage = Some((size, view));
    }

    /// Puts parts on the stage's app, and lets each set itself up.
    pub fn use_parts(&mut self, parts: &'static [&'static dyn Part]) {
        let prefs = std::mem::take(&mut self.prefs);
        let palette = self.look().palette;
        *self = App::with_parts(parts);
        self.prefs = prefs;
        self.set_palette(palette);
    }

    /// A server that answers with a function, for a test that counts calls or changes its mind.
    /// A command not listed fails.
    pub fn serve(&mut self, commands: &[&str], answer: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) {
        let answer = Arc::new(answer);
        let one = |cmd: &&str| {
            let (cmd, answer) = (cmd.to_string(), answer.clone());
            let run = Arc::new({
                let cmd = cmd.clone();
                move |args: &Value| answer(&cmd, args)
            }) as ui_wire::Answer;
            (cmd, run)
        };
        self.fixture_wire(Wire::fixture(commands.iter().map(one).collect()));
    }

    /// Hands the app an event, as the server would.
    pub fn server_event(&mut self, name: &str, payload: Value, tx: &mut rune::Tx) {
        let name = name.to_string();
        self.signal(ui_wire::Signal::Event { name, payload }, tx);
    }

    /// What the server answers each command with. One missing fails, naming itself.
    pub fn answers(&mut self, answers: &[(&str, Value)]) {
        let answer = |v: &Value| {
            let v = v.clone();
            Arc::new(move |_: &Value| Reply::Ok(v.clone())) as ui_wire::Answer
        };
        let map: HashMap<_, _> = answers.iter().map(|(cmd, v)| (cmd.to_string(), answer(v))).collect();
        self.fixture_wire(Wire::fixture(map));
    }

    /// [`App::answers`] for replies that read their call, or refuse it.
    pub fn answer_with(&mut self, cmds: &[&str], answer: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) {
        let answer = Arc::new(answer);
        let each = |cmd: &&str| {
            let (cmd, answer) = (cmd.to_string(), answer.clone());
            (
                cmd.clone(),
                Arc::new(move |args: &Value| answer(&cmd, args)) as ui_wire::Answer,
            )
        };
        self.fixture_wire(Wire::fixture(cmds.iter().map(each).collect()));
    }
}
