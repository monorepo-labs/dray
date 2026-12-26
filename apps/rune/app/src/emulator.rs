//! Hands the terminal part its emulator: neither crate may name the other.

use std::sync::Arc;

use part_terminal::{Colours, Said, Say};
use rune::{El, KeyEvent, Tx};
use ui_base::{App, Part, Place};
use ui_term::{Engine, Theme};

pub struct Emulator;

impl Part for Emulator {
    fn id(&self) -> &'static str {
        "emulator"
    }

    fn init(&self, app: &mut App) {
        part_terminal::use_engine(app, make);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        // Drawn with every frame, and so ahead of the first fit.
        if let Place::Overlay = place {
            ui_term::set_scale(app.window.get().scale);
        }
        None
    }
}

fn make(say: Say) -> Box<dyn part_terminal::Engine> {
    let say = move |said| {
        say(match said {
            ui_term::Said::Data(data) => Said::Data(data),
            ui_term::Said::Link { url, outside } => Said::Link { url, outside },
            ui_term::Said::Changed => Said::Changed,
        })
    };
    Box::new(Screen(Engine::new(Arc::new(say))))
}

struct Screen(Engine);

impl part_terminal::Engine for Screen {
    fn feed(&mut self, data: &str, again: bool, parsed: Box<dyn FnOnce() + Send>) {
        match again {
            true => self.0.replay(data.as_bytes()),
            false => self.0.write(data.as_bytes()),
        }
        parsed();
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn fit(&mut self, width: f32, height: f32) -> (u16, u16) {
        let size = self.0.fit(width, height);
        (size.rows, size.cols)
    }

    fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        self.0.key(key, tx)
    }

    fn draw(&self, colours: &Colours, focused: bool) -> El {
        self.0.view(Theme::new(colours.background, colours.foreground), focused)
    }
}
