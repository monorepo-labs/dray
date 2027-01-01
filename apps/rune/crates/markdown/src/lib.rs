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
mod media;
#[cfg(test)]
mod message_tests;
mod pieces;
mod remend;
mod render;
mod run;
mod state;
mod table;
mod tree;

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};

use rune::{Color, El, TextStyle, Tx, memo};
use ui_base::App;
use ui_theme::{Theme, shell, type_};

pub use doc::markdown_doc;
pub use file_link::file_link;
pub use inline_mark::{inline_button, inline_link, inline_mark};
pub use link_dialog::{ask_link, link_dialog};
pub use media::{media, video, watch_video};
pub use pieces::copies_whole;
pub use render::{OpenFile, Whose, file_id, follow, open_url, url_id};
pub use run::{Ink, Run, Underline};
pub use state::{Menu, Reading, fold_all};
pub use table::TableMenu;
pub use tree::Paths;

/// A text to draw as Markdown.
pub struct Markdown {
    key: String,
    message: Option<String>,
    source: String,
    streaming: bool,
    paths: Paths,
    font: TextStyle,
    color: Option<Color>,
    width: f32,
    hugs: bool,
    joined: bool,
    plain: bool,
    words: bool,
    swaps: Option<Swaps>,
    whose: Whose,
}

/// A picture or a link a caller may draw itself.
pub struct Named<'a> {
    pub url: &'a str,
    /// A picture's words. A link's where it holds text alone, or else its address.
    pub name: &'a str,
    pub picture: bool,
}

/// What stands on a line of its own in place of the one named, and how wide it
/// would like to be. The key is its own.
pub type Swaps = fn(&App, String, Named) -> Option<(El, f32)>;

impl Markdown {
    /// `source`, drawn under `key`, which no other text on screen may have.
    pub fn new(key: impl Into<String>, source: impl Into<String>) -> Markdown {
        Markdown {
            key: key.into(),
            message: None,
            source: source.into(),
            streaming: false,
            paths: Paths::Off,
            font: type_::CHAT,
            color: None,
            width: shell::COLUMN,
            hugs: false,
            joined: false,
            plain: false,
            words: false,
            swaps: None,
            whose: Whose::default(),
        }
    }

    /// It is still arriving: a mark not yet closed is drawn as it will be.
    pub fn streaming(mut self, on: bool) -> Self {
        self.streaming = on;
        self
    }

    /// The message it is, wherever it is drawn: what the reader scrolled in it
    /// stands as they left it. Its key, unless said.
    pub fn message(mut self, id: impl Into<String>) -> Self {
        self.message = Some(id.into());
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

    /// Its words' colour, the look's foreground unless said.
    pub fn ink(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// The most room a picture in a line may take, the chat's column unless said.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// As wide as its widest line asks for, up to its [`Markdown::width`], for a
    /// bubble round it.
    pub fn hug(mut self) -> Self {
        self.hugs = true;
        self
    }

    /// Its words are part of the selection of what is round it, as a chat's are,
    /// and no selection of their own.
    pub fn joined(mut self) -> Self {
        self.joined = true;
        self
    }

    /// Its links look like the words round them and its pictures stand bare, as a
    /// page's do where it gives them no style of its own.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// Draws its words alone, for a caller that shows its [`media`] itself.
    pub fn words(mut self) -> Self {
        self.words = true;
        self
    }

    /// Has `swaps` draw the pictures and links it knows. It may read anything, so
    /// the text is drawn anew each time.
    pub fn swapping(mut self, swaps: Swaps) -> Self {
        self.swaps = Some(swaps);
        self
    }

    /// Draws it, with its folds, copies and pictures as the app holds them.
    pub fn render(mut self, app: &App) -> El {
        self.whose.open = self.whose.open.map(|open| state::opens_with(&self.key, open));
        self.draw(app.look(), Some(app))
    }

    fn draw(&self, look: &Theme, app: Option<&App>) -> El {
        let reading = app.and_then(|app| app.part::<Reading>());
        let build = || {
            let cuts = !self.hugs && pieces::may_cut(&self.source);
            let counts = cuts || reading.is_some_and(|r| r.given(&self.key).is_some());
            let mended = self.streaming.then(|| remend::remend(&self.source));
            let nodes = tree::parse(mended.as_deref().unwrap_or(&self.source), self.paths, self.streaming);
            let mut draw = render::Draw {
                look,
                app,
                reading,
                key: &self.key,
                message: self.message.as_deref().unwrap_or(&self.key),
                paths: self.paths,
                font: self.font,
                color: self.color.unwrap_or(look.c.foreground),
                streaming: self.streaming,
                plain: self.plain,
                words: self.words,
                swaps: self.swaps,
                whose: self.whose.clone(),
                place: Cell::new(render::Place {
                    room: self.room_now(reading, counts),
                    item: false,
                    column: self.hugs,
                    cell: false,
                    indent: 0.0,
                }),
                met: Cell::new(0),
                shown: Cell::new(0),
                asks: RefCell::default(),
                all: Vec::new(),
                nth: Cell::new(0),
                open_code: None,
                widest: Cell::new(0.0),
                fits: Cell::new(cuts),
                given: self.width,
                names: pieces::Names::new(&self.key),
                base: self.base(look),
            };
            draw.gather(&nodes);
            let message = draw.root(&nodes, self.hugs.then_some(self.width));
            match self.joined {
                true => message.selection_group(false),
                false => copies_whole(message.selection_group(true)),
            }
        };
        if self.swaps.is_some() {
            return build();
        }
        // A recording plays, and its player is drawn new each frame.
        if self.paths != Paths::Off && !self.words && app.is_some() && names_video(&self.source) {
            return build();
        }
        let code_theme = app.and_then(|app| app.prefs.str(ui_code::CODE_THEME_KEY));
        let pictures = app.map(ui_pictures::version);
        let version = (self.version(look, reading), pictures, code_theme, ui_code::version());
        memo(self.key.as_str(), version, build)
    }

    /// How wide it is, as far as is known.
    fn room(&self, reading: Option<&Reading>) -> f32 {
        match reading.filter(|_| !self.hugs) {
            Some(r) => self.width.min(r.width(&self.key)),
            // What it takes is no measure of the room it has.
            None => self.width,
        }
    }

    /// [`Self::room`], measured as this very drawing is laid out where that counts and the
    /// width it was last given does not tell.
    fn room_now(&self, reading: Option<&Reading>, counts: bool) -> f32 {
        let told = |r: &Reading| r.given(&self.key) == Some(self.width);
        if !counts || reading.is_none_or(told) {
            return self.room(reading);
        }
        let laid = ui_base::laid_width(&self.key).map(f32::floor);
        laid.map_or_else(|| self.room(reading), |w| self.width.min(w))
    }

    /// Everything a drawing reads, so one that would come out the same is kept.
    fn version(&self, look: &Theme, reading: Option<&Reading>) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        (&self.source, self.base(look)).hash(&mut hash);
        reading
            .map(|r| (r.version(&self.key), self.room(reading).to_bits()))
            .hash(&mut hash);
        hash.finish()
    }

    /// The same, but for its words and what the reader did with them.
    fn base(&self, look: &Theme) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        (
            self.streaming,
            self.hugs,
            self.joined,
            self.plain,
            self.words,
            self.paths,
            look.version(),
        )
            .hash(&mut hash);
        (
            self.font.size.to_bits(),
            self.font.line_height.to_bits(),
            self.width.to_bits(),
        )
            .hash(&mut hash);
        self.color
            .map(|c| [c.r, c.g, c.b, c.a].map(f32::to_bits))
            .hash(&mut hash);
        (&self.whose.session, &self.whose.cwd, self.whose.local).hash(&mut hash);
        (self.whose.open.is_some(), &self.message).hash(&mut hash);
        hash.finish()
    }
}

/// Whether `source` could name a video. One it only seems to name costs a
/// redraw; one missed would not play.
fn names_video(source: &str) -> bool {
    let ends = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "m4a"];
    source.match_indices('.').any(|(i, _)| {
        let rest = &source.as_bytes()[i + 1..];
        ends.iter().any(|end| {
            let (name, after) = rest.split_at(end.len().min(rest.len()));
            name.eq_ignore_ascii_case(end.as_bytes()) && !after.first().is_some_and(u8::is_ascii_alphanumeric)
        })
    })
}

/// `source` as a reply, for a caller with no app to hand: nothing in it folds
/// or remembers a copy, and no path opens. [`Markdown`] does all of it.
pub fn reply(look: &Theme, key: impl Into<String>, source: impl Into<String>, streaming: bool) -> El {
    Markdown::new(key, source).streaming(streaming).draw(look, None)
}
