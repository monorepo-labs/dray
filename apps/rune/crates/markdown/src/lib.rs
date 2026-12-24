//! Markdown as Dray draws it: replies, documents, issue and pull request bodies.
//!
//! [`Markdown`] parses with Rune's own Markdown parser, then makes the same tree
//! of elements React's plugins make (`tree`), raw HTML included, and draws that.
//! Rune's finished Markdown view is not used: it has no HTML, no pictures in a
//! link or a heading, and no cap on a table's column.

mod clean;
mod code;
mod doc;
mod file_link;
mod html;
mod inline_mark;
mod link_dialog;
mod marks;
pub mod picture;
mod remend;
mod render;
mod run;
mod state;
mod table;
mod tree;

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};

use rune::{El, TextStyle, Tx, memo};
use ui_base::App;
use ui_theme::{Theme, shell, type_};

pub use doc::markdown_doc;
pub use file_link::file_link;
pub use inline_mark::{inline_button, inline_link, inline_mark};
pub use link_dialog::{ask_link, link_dialog};
pub use render::{OpenFile, Whose, open_url};
pub use run::{Ink, Run, Underline};
pub use state::{Menu, Reading};
pub use tree::Paths;

/// A text to draw as Markdown.
pub struct Markdown {
    key: String,
    source: String,
    streaming: bool,
    paths: Paths,
    font: TextStyle,
    width: f32,
    whose: Whose,
}

impl Markdown {
    /// `source`, drawn under `key`, which no other text on screen may have.
    pub fn new(key: impl Into<String>, source: impl Into<String>) -> Markdown {
        Markdown {
            key: key.into(),
            source: source.into(),
            streaming: false,
            paths: Paths::Off,
            font: type_::CHAT,
            width: shell::COLUMN,
            whose: Whose::default(),
        }
    }

    /// It is still arriving: a mark not yet closed is drawn as it will be.
    pub fn streaming(mut self, on: bool) -> Self {
        self.streaming = on;
        self
    }

    /// Which paths in it open. None, unless said.
    pub fn paths(mut self, paths: Paths) -> Self {
        self.paths = paths;
        self
    }

    /// The task it belongs to, whose folder its paths are read against.
    pub fn session(mut self, app: &App, id: &str) -> Self {
        self.whose.session = Some(id.into());
        self.whose.cwd = app
            .store
            .session(id)
            .map(|s| s.cwd.clone())
            .filter(|cwd| !cwd.is_empty());
        self.whose.local = true;
        self
    }

    /// Whose files it names, where that is no task on the list.
    pub fn whose(mut self, whose: Whose) -> Self {
        self.whose = whose;
        self
    }

    /// Opens a file somewhere other than the task's own Files view.
    pub fn on_open(mut self, open: impl Fn(&mut App, &str, Option<u32>, &mut Tx) + 'static) -> Self {
        self.whose.open = Some(std::rc::Rc::new(open));
        self
    }

    /// Its text's size, `type_::CHAT` unless said.
    pub fn font(mut self, font: TextStyle) -> Self {
        self.font = font;
        self
    }

    /// The most room a picture in a line may take, the chat's column unless said.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Draws it, with its folds, copies and pictures as the app holds them.
    pub fn render(self, app: &App) -> El {
        table::float_menu(app, &self.key);
        self.draw(app.look(), app.part::<Reading>())
    }

    fn draw(&self, look: &Theme, reading: Option<&Reading>) -> El {
        memo(self.key.as_str(), self.version(look, reading), || {
            let mended = self.streaming.then(|| remend::remend(&self.source));
            let nodes = tree::parse(mended.as_deref().unwrap_or(&self.source), self.paths, self.streaming);
            let draw = render::Draw {
                look,
                reading,
                key: &self.key,
                paths: self.paths,
                font: self.font,
                streaming: self.streaming,
                whose: self.whose.clone(),
                place: Cell::new(render::Place {
                    room: self.width,
                    item: false,
                }),
                met: Cell::new(0),
                shown: Cell::new(0),
                asks: RefCell::default(),
                widest: Cell::new(0.0),
            };
            draw.root(&nodes)
        })
    }

    /// Everything a drawing reads, so one that would come out the same is kept.
    fn version(&self, look: &Theme, reading: Option<&Reading>) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        self.source.hash(&mut hash);
        (self.streaming, self.paths, look.version()).hash(&mut hash);
        (
            self.font.size.to_bits(),
            self.font.line_height.to_bits(),
            self.width.to_bits(),
        )
            .hash(&mut hash);
        (&self.whose.session, &self.whose.cwd, self.whose.local).hash(&mut hash);
        reading.map(|r| r.version(&self.key)).hash(&mut hash);
        hash.finish()
    }
}

/// `source` as a reply, for a caller with no app to hand: nothing in it folds
/// or remembers a copy, and no path opens. [`Markdown`] does all of it.
pub fn reply(look: &Theme, key: impl Into<String>, source: impl Into<String>, streaming: bool) -> El {
    Markdown::new(key, source).streaming(streaming).draw(look, None)
}
