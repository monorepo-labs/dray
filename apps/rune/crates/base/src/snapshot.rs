//! Draws a part on its own, with no window and no server.
//!
//! A part's `examples/snap.rs` is `ui_base::snapshot::run(SCENES)`; `./snap
//! <part>` builds it and writes a PNG per scene. Rune's own flags all work:
//! `--list-scenes`, `--script`, `--tree`, `--strip`, `--video`.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{El, Env, Runtime};
use serde_json::Value;
use ui_wire::{Reply, Wire};

use crate::appearance::Looks;
use crate::{App, Part};

/// A name, and what puts the app in the state to draw.
pub type Scene = (&'static str, fn(&mut App));

/// A reply that never lands, for what the wait for one looks like.
pub const WAITING: Reply = Err(Value::Null);

/// Runs Rune's snapshot tool over `scenes`. `DRAY_UI_MODE=light` and
/// `DRAY_UI_THEME=gruvbox` draw them in another look, and `DRAY_UI_GLASS=1` as a
/// Mac's window is, clear where its material would be.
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
        if std::env::var("DRAY_UI_GLASS").is_ok_and(|on| on == "1") {
            app.looks = Looks::new(app.look().palette, true);
        }
        app
    };
    let spec = crate::window::spec(init);
    crate::window::host(rune::AppSpec { scenes, ..spec }).run();
}

/// The window on `app` with nothing on screen, for a test that presses keys and
/// reads what is focused.
pub fn runtime(app: App, size: (f32, f32)) -> Runtime<App> {
    crate::window::headless(app, size, Env::new(true, 1.0))
}

/// The window on `app` with no screen, for a test to press and type in. Call
/// `frame` once to draw it.
pub fn headless(app: App) -> rune::Runtime<App> {
    let spec = crate::window::spec(App::bare);
    let size = spec.size;
    crate::window::host(spec)
        .with_state(app)
        .headless_runtime(size, rune::Env::default())
}

impl App {
    /// Draws `view` alone, `size` points, where the window would be. The PNG is cut to it.
    pub fn stage(&mut self, size: (f32, f32), view: fn(&App) -> El) {
        self.stage = Some((size, view));
    }

    /// Puts parts on the stage's app, and lets each set itself up.
    pub fn use_parts(&mut self, parts: &'static [&'static dyn Part]) {
        let prefs = std::mem::take(&mut self.prefs);
        let looks = std::mem::replace(&mut self.looks, Looks::new(Default::default(), false));
        *self = App::saved(parts, prefs);
        self.looks = looks;
        self.init_parts();
    }

    /// Puts the jump digits up, as holding the modifier down does.
    pub fn show_jump(&mut self) {
        self.number_rows();
    }

    /// Hands the app an event, as this machine's server would.
    pub fn server_event(&mut self, name: &str, payload: Value, tx: &mut rune::Tx) {
        let event = ui_wire::Event {
            server: ui_wire::LOCAL.into(),
            name: name.into(),
            payload,
        };
        self.signal(ui_wire::Signal::Event(event), tx);
    }

    /// What the server answers each command with. One missing fails, naming itself.
    pub fn answers(&mut self, answers: &[(&str, Value)]) {
        let own: Vec<_> = answers.iter().map(|(cmd, v)| (*cmd, Reply::Ok(v.clone()))).collect();
        self.replies(&own);
    }

    /// [`App::answers`] where some are refusals, or [`WAITING`] for good.
    pub fn replies(&mut self, replies: &[(&str, Reply)]) {
        let answer = |reply: &Reply| {
            let reply = reply.clone();
            Arc::new(move |_: &Value| reply.clone()) as ui_wire::Answer
        };
        let map: HashMap<_, _> = replies.iter().map(|(cmd, r)| (cmd.to_string(), answer(r))).collect();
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

    /// What every other machine answers, as `answer(server, cmd, args)`. Call it
    /// after [`App::answers`], which starts a new wire.
    pub fn answer_elsewhere(&mut self, answer: impl Fn(&str, &str, &Value) -> Reply + Send + Sync + 'static) {
        self.wire().reach(Arc::new(Elsewhere(answer)));
    }

    /// [`App::answer_with`], every other machine answering the same.
    pub fn answer_everywhere(&mut self, cmds: &[&str], answer: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) {
        let answer = Arc::new(answer);
        let (known, here) = (
            cmds.iter().map(|cmd| cmd.to_string()).collect::<Vec<_>>(),
            answer.clone(),
        );
        self.answer_with(cmds, move |cmd, args| here(cmd, args));
        self.answer_elsewhere(move |_, cmd, args| match known.iter().any(|k| k == cmd) {
            true => answer(cmd, args),
            false => Err(format!("unknown command: {cmd}").into()),
        });
    }
}

struct Elsewhere<F>(F);

impl<F: Fn(&str, &str, &Value) -> Reply + Send + Sync> ui_wire::Remotes for Elsewhere<F> {
    fn call(&self, server: &str, _: u64, cmd: &str, args: Value, done: ui_wire::Done) {
        done((self.0)(server, cmd, &args));
    }

    fn cancel(&self, _: &str, _: u64) {}

    fn address(&self, server: &str) -> Result<ui_wire::Address, String> {
        Err(format!("{server} is a fixture, with no files"))
    }
}
