//! Draws a message's tree: blocks one under another with their margins
//! collapsed as a page's are, each run of inline content as one text.

use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use rune::{
    Align, Color, Curve, Cycle, El, InlineAlign, PointerButton, ScrollPos, ScrollSource, SpanBox, TextStyle, Tx,
    WheelEvent, col, el, row, text,
};
use ui_base::store::place::{LOCAL, qualify, server_of, split};
use ui_base::{Action, App, Place as Spot, Shown, opens};
use ui_pictures::{Layers, Picture, Room};
use ui_text::borrowed::{MediaKind, media_kind};
use ui_text::file_path::absolute_path;
use ui_text::highlight::Kind;
use ui_theme::{Theme, fade, radius, type_};

use crate::pieces::{self, GROUP, Names};
use crate::run::{Ink, Run, Underline};
use crate::state::{self, Reading};
use crate::tree::{Element, Face, Node, Paths};
use crate::{Named, Swaps};

/// Something shown that has to be read first.
#[derive(Clone, PartialEq)]
pub enum Ask {
    /// A picture drawn by a copy that keeps itself read ([`ui_pictures::placed`]).
    Picture(Picture),
    /// One that is drawn only once it is in, so it is read for as long as it is asked for.
    Whole(Picture),
    /// The path of what may be a recording.
    Film(String),
}

/// A picture, as far as it has come.
enum Come {
    Reading,
    Failed,
    /// Its size, and what to draw once that is in too.
    In((f32, f32), Option<Layers>),
}

/// Opens a file somewhere of the caller's choosing.
pub type OpenFile = Rc<dyn Fn(&mut App, &str, Option<u32>, &mut Tx)>;

/// Whose message it is, which is where its files are.
#[derive(Clone, Default)]
pub struct Whose {
    pub session: Option<String>,
    pub cwd: Option<String>,
    /// Its files can be read, here or on the machine `cwd` names.
    pub local: bool,
    pub open: Option<OpenFile>,
}

impl Whose {
    /// The machine its agent runs on, whose paths are the ones it names.
    fn server(&self) -> &str {
        self.cwd.as_deref().map_or(LOCAL, server_of)
    }

    /// An editor here can open its files.
    fn near(&self) -> bool {
        self.local && self.server() == LOCAL
    }
}

/// What a drawing carries down the tree.
pub struct Draw<'a> {
    pub look: &'a Theme,
    pub app: Option<&'a App>,
    pub reading: Option<&'a Reading>,
    pub key: &'a str,
    /// What it is known by however it is drawn.
    pub message: &'a str,
    pub paths: Paths,
    pub font: TextStyle,
    pub color: Color,
    pub streaming: bool,
    pub plain: bool,
    /// Its pictures and recordings are drawn elsewhere.
    pub words: bool,
    pub swaps: Option<Swaps>,
    pub whose: Whose,
    /// Tables, folds and fences met so far, which names each.
    pub met: Cell<usize>,
    /// Pictures met so far, apart from the rest: one turns up whenever it is
    /// fetched, and must not rename a fold the reader has opened.
    pub shown: Cell<usize>,
    /// The widest line met on its way to a table's column.
    pub widest: Cell<f32>,
    /// A picture in a line has to be told the room it has.
    pub fits: Cell<bool>,
    /// The most room the message may take, however wide it is laid out.
    pub given: f32,
    pub place: Cell<Place>,
    /// Everything shown here that has to be read.
    pub asks: RefCell<Vec<Ask>>,
    /// The message's pictures and recordings, which the viewer steps through.
    pub all: Vec<Shown>,
    /// How many of `all` are drawn so far.
    pub nth: Cell<usize>,
    /// The code a message still arriving ends in, which may yet grow.
    pub open_code: Option<String>,
    pub names: Names,
    /// Everything read but the words and what the reader did, hashed.
    pub base: u64,
}

/// Where in the message is being drawn.
#[derive(Clone, Copy)]
pub struct Place {
    /// How wide a picture may be here.
    pub room: f32,
    /// Somewhere inside a list's item, where a list is indented.
    pub item: bool,
    /// In a table's cell, whose column asks how wide this would like to be, or
    /// in a message that hugs its words.
    pub column: bool,
    /// In a table's cell.
    pub cell: bool,
    /// How far in from there it is drawn.
    pub indent: f32,
}

/// Something that takes a line of its own, and the room it asks for around it.
pub struct Block {
    pub el: El,
    pub top: f32,
    pub bottom: f32,
}

impl Block {
    fn new(el: El, top: f32, bottom: f32) -> Block {
        Block { el, top, bottom }
    }
}

/// Blocks as one, and the margins that reach past its ends.
pub struct Stack {
    pub rows: Vec<El>,
    pub top: f32,
    pub bottom: f32,
}

/// Where the text of a block stands.
#[derive(Clone, Copy, PartialEq)]
enum In {
    /// Straight in the message, whose children keep 16px apart.
    Root,
    /// In a paragraph or heading, whose pictures sit in the line.
    Line,
    /// In a list item, whose paragraphs run on.
    Item,
    Other,
}

/// Gathers inline content until a block interrupts it.
struct Flow<'d, 'a> {
    draw: &'d Draw<'a>,
    run: Run,
    blocks: Vec<Block>,
    spot: In,
    copy: Copying,
    /// The links and inline code still open round what comes next.
    wraps: Vec<Wrap>,
}

/// A link or inline code, from where it began in the run being gathered.
struct Wrap {
    start: usize,
    kind: Wrapping,
}

enum Wrapping {
    Link {
        id: String,
        help: Option<String>,
        line: Underline,
    },
    Chip(SpanBox),
}

impl Wrap {
    fn put(&self, run: &mut Run) {
        match &self.kind {
            Wrapping::Link { id, help, line } => run.link(self.start, id.clone(), help.clone(), *line),
            Wrapping::Chip(chip) => run.boxed(self.start, *chip),
        }
    }
}

/// How a text parts from its neighbours when copied together, and what goes before it.
#[derive(Clone, Copy)]
pub enum Copying {
    /// A blank line after it, which a heading has none of.
    Paragraph,
    Line,
    /// A table's cell: a tab between two, a new line after a row.
    Cell {
        first: bool,
    },
}

const GAP: f32 = 16.0;

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "hr"
            | "pre"
            | "table"
            | "details"
            | "summary"
            | "section"
            | "div"
            | "dl"
            | "dt"
            | "dd"
    )
}

/// The most room a picture in a message is drawn in. Its width is the column's.
const ROOM: Room = Room::Within(f32::INFINITY, 288.0);

impl<'a> Draw<'a> {
    /// The whole message, its first and last margins dropped. With `hug` it
    /// takes only what its widest line asks for, up to that.
    pub fn root(&self, nodes: &[Node], hug: Option<f32>) -> El {
        let ink = Ink::new(self.font, self.color);
        let stack = stack(self.flow(nodes, ink, In::Root, Copying::Paragraph));
        // Here and not where each is drawn: one that fails gives its place back
        // to the words round it, and must go on being watched.
        let asks = self.asks.take().into_iter().map(|ask| {
            let ask = match ask {
                Ask::Picture(picture) => ui_pictures::ask(self.key, &picture, ROOM),
                Ask::Whole(picture) => ui_pictures::watch(self.key, None, &picture),
                Ask::Film(path) => el()
                    .key(format!("{}/film/{path}", self.key))
                    .on_mount(move |app: &mut App, _: &mut Tx| state::admit(app, &path)),
            };
            ask.pin(Some(0.0), Some(0.0), None, None)
        });
        let (key, live) = (self.key.to_string(), self.streaming);
        // A row that comes or goes as a chat scrolls must not have it all drawn again.
        let gone = move |app: &mut App, tx: &mut Tx| {
            if !app.part_mut::<Reading>().forget(&key, live) {
                tx.live_only();
            }
        };
        let message = col()
            .key(self.key.to_string())
            .w_full()
            .on_unmount(gone)
            .children(stack.rows)
            .children(asks.collect::<Vec<_>>());
        if let Some(most) = hug {
            // A hair over, or rounding wraps the last word of the widest line.
            return message.w((self.widest.get() + 0.5).ceil().min(most));
        }
        if !self.fits.get() {
            return message;
        }
        let (key, given) = (self.key.to_string(), self.given);
        message.on_layout_tx(move |app: &mut App, [_, _, width, _], tx: &mut Tx| {
            if !app.part_mut::<Reading>().laid_out(&key, width, given) {
                tx.live_only();
            }
        })
    }

    /// `nodes` as blocks.
    pub fn flow_other(&self, nodes: &[Node], ink: Ink, copy: Copying) -> Vec<Block> {
        self.flow(nodes, ink, In::Other, copy)
    }

    fn flow(&self, nodes: &[Node], ink: Ink, spot: In, copy: Copying) -> Vec<Block> {
        let mut flow = Flow::new(self, spot, copy);
        flow.nodes(nodes, ink);
        flow.close(ink);
        flow.blocks
    }

    /// A name of its own for the next table, fold or fence.
    pub fn next(&self) -> String {
        self.met.set(self.met.get() + 1);
        format!("{}/{}", self.key, self.met.get())
    }

    /// A name for the next picture, taken whether or not it is in yet.
    fn next_picture(&self) -> String {
        self.shown.set(self.shown.get() + 1);
        format!("{}/picture/{}", self.key, self.shown.get())
    }

    /// Runs `f` with the message's place changed to `place`.
    pub fn within<T>(&self, place: Place, f: impl FnOnce() -> T) -> T {
        let outer = self.place.replace(place);
        let out = f();
        self.place.set(outer);
        out
    }

    fn room(&self) -> f32 {
        self.place.get().room
    }

    /// Says how wide something in a table's column would like to be. Nothing
    /// else asks, and measuring a text costs as much as laying it out.
    pub fn widen(&self, width: impl FnOnce() -> f32) {
        if self.place.get().column {
            let width = width() + self.place.get().indent;
            self.widest.set(self.widest.get().max(width));
        }
    }

    /// Lists what the message shows, ahead of drawing it.
    pub fn gather(&mut self, nodes: &[Node]) {
        let mut all = Vec::new();
        self.media(nodes, &mut all);
        self.all = all;
        self.open_code = self.streaming.then(|| last_code(nodes)).flatten();
    }

    /// The pictures and recordings `nodes` show, in the order a page has them.
    fn media(&self, nodes: &[Node], out: &mut Vec<Shown>) {
        for node in nodes {
            match node {
                Node::Path { path, kids, .. } => {
                    self.media(kids, out);
                    if let Some(path) = self.absolute(path)
                        && let Some(kind) = self.shows(&path)
                    {
                        out.push(shown(&path, kind == MediaKind::Video));
                    }
                }
                Node::Picture { path, .. } => out.extend(self.absolute(path).map(|path| shown(&path, false))),
                Node::Pictures(kids) => {
                    for kid in kids {
                        let Some(e) = kid.el() else {
                            self.media(std::slice::from_ref(kid), out);
                            continue;
                        };
                        let src = e.attr("src").filter(|src| *src != INCOMPLETE);
                        let name = e.attr("alt").filter(|alt| !alt.is_empty()).unwrap_or("image");
                        out.extend(src.map(|src| Shown {
                            src: src.into(),
                            name: name.into(),
                            video: false,
                        }));
                    }
                }
                Node::El(e) => self.media(&e.kids, out),
                Node::Text(_) => {}
            }
        }
    }

    /// What a link to `path` shows under itself.
    pub fn shows(&self, path: &str) -> Option<MediaKind> {
        match self.paths {
            _ if self.words => None,
            Paths::Written => crate::file_link::filed(path),
            _ => media_kind(path),
        }
    }

    /// What the viewer opens on from `src`: a reply's pictures and recordings
    /// are one set to look through, and a document's each its own.
    fn beside(&self, src: &str, name: &str, video: bool) -> (Vec<Shown>, usize) {
        let there = |s: &Shown| match s.video {
            true => self.plays(&s.src),
            false => !matches!(self.picture(&s.src), Come::Failed),
        };
        // One shown twice stands in two places. Drawn out of turn, it is found
        // by its address.
        let nth = self.nth.replace(self.nth.get() + 1);
        let here = self.all.get(nth).filter(|s| s.src == src).map(|_| nth);
        let here = here.or_else(|| self.all.iter().position(|s| s.src == src));
        match here {
            Some(here) if self.paths == Paths::Found => {
                let before = self.all[..here].iter().filter(|s| there(s)).count();
                (self.all.iter().filter(|s| there(s)).cloned().collect(), before)
            }
            _ => {
                let own = Shown {
                    src: src.into(),
                    name: name.into(),
                    video,
                };
                (vec![own], 0)
            }
        }
    }

    /// Whether the file at `path` turned out to be a recording.
    fn plays(&self, path: &str) -> bool {
        self.reading.is_some_and(|r| r.plays(path))
    }

    /// `picture`, which opens the viewer on `items[at]`, itself.
    fn opens(&self, picture: El, (items, at): (Vec<Shown>, usize), name: &str, alt: String) -> El {
        let label = if alt.is_empty() { name.to_string() } else { alt };
        if self.app.is_none() {
            return picture.role("img").label(label);
        }
        picture
            .role("button")
            .label(label)
            .focusable(true)
            .press_on_return()
            .cursor(rune::Cursor::ZoomIn)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let items = items.clone();
                app.act(Action::ViewMedia { items, at }, tx);
            })
    }

    fn ask(&self, ask: Ask) {
        let mut asks = self.asks.borrow_mut();
        if self.app.is_some() && !asks.contains(&ask) {
            asks.push(ask);
        }
    }

    fn ask_file(&self, path: &str) {
        if self.whose.local {
            self.ask(Ask::Picture(Picture::file(path)));
        }
    }

    /// The picture at `src`, a path or an address, which is its key too.
    fn picture(&self, src: &str) -> Come {
        let Some(app) = self.app else { return Come::Reading };
        let drawn = ui_pictures::shown(app, src);
        match drawn.size {
            _ if drawn.failed => Come::Failed,
            Some(size) => Come::In((size.w as f32, size.h as f32), drawn.layers()),
            None => Come::Reading,
        }
    }

    /// The picture at the address `src`, asked for as `ask` says.
    fn web_picture(&self, src: &str, ask: fn(Picture) -> Ask) -> Come {
        // A path is on nobody's web, and is what a file is known by.
        if !src.starts_with("http") {
            return Come::Failed;
        }
        self.ask(ask(Picture::url(src)));
        self.picture(src)
    }

    pub fn absolute(&self, path: &str) -> Option<String> {
        let path = absolute_path(path, self.whose.cwd.as_deref())?;
        Some(qualify(&path, self.whose.server()))
    }
}

/// `e`, whose links go where `whose` say. A middle click does nothing, as in React.
/// A press takes the caret out of the composer, since a browser's focuses the link.
pub fn linked(e: El, whose: &Whose) -> El {
    let whose = whose.clone();
    e.on_link::<App>(move |app, id, tx| {
        if tx.button() != PointerButton::Middle {
            tx.blur();
            follow(app, &whose, id, tx);
        }
    })
}

/// What a link's id says it opens.
pub fn url_id(url: &str) -> String {
    format!("url:{url}")
}

pub fn file_id(path: &str, line: Option<u32>) -> String {
    format!("file:{}:{path}", line.unwrap_or_default())
}

/// Goes where a link leads. ⌘ or Ctrl leaves the app for it.
pub fn follow(app: &mut App, whose: &Whose, id: &str, tx: &mut Tx) {
    let mods = tx.mods();
    let away = mods.cmd || mods.ctrl;
    if let Some(url) = id.strip_prefix("url:") {
        return open_url(app, url, away, tx);
    }
    let Some((line, path)) = id.strip_prefix("file:").and_then(|f| f.split_once(':')) else {
        return;
    };
    let line = line.parse().ok().filter(|n| *n > 0);
    if let Some(open) = whose.open.clone().filter(|_| !(away && whose.near())) {
        return open(app, path, line, tx);
    }
    if away && whose.near() {
        return ui_open_with::open_file(app, path, line);
    }
    let Some(session) = whose.session.clone().or_else(|| app.nav.session.clone()) else {
        return;
    };
    let path = path.to_string();
    app.act(Action::OpenFile { session, path, line }, tx);
}

/// Opens a web address in Dray's browser, or the system's with `away`.
pub fn open_url(app: &mut App, url: &str, away: bool, tx: &mut Tx) {
    if url.is_empty() {
        return;
    }
    if !away {
        return app.act(Action::OpenUrl(url.into()), tx);
    }
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open a link: {e:?}");
    }
}

/// How close to its end code still being written follows its newest line.
const AT_END: f32 = 8.0;

/// The scroller of the block `id`.
fn scroller(id: &str) -> String {
    format!("{id}/scroll")
}

/// Which of its message's blocks `id` is.
fn nth(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(_, nth)| nth)
}

impl Draw<'_> {
    /// What the block `id` scrolls in, noting where the reader leaves it. It keeps
    /// a sideways wheel to itself: the panel round it would take that for a swipe
    /// to its next tab.
    pub fn scroller(&self, id: &str, growing: bool) -> El {
        let key = scroller(id);
        let e = col().w_full().key(key.clone());
        let e = e.on_wheel(move |_: &mut App, e: WheelEvent, tx: &mut Tx| {
            let across = e.dx.abs() > e.dy.abs();
            if across {
                tx.forward_wheel_to(key.clone());
                tx.live_only();
            }
            across
        });
        let (message, nth) = (self.message.to_string(), nth(id).to_string());
        e.on_scroll_offset_state(move |app: &mut App, pos: ScrollPos, tx: &mut Tx| {
            tx.live_only();
            let by_hand = matches!(
                pos.source,
                ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
            );
            if by_hand {
                let [x, y] = pos.offset;
                let follows = growing && pos.max[1] - y < AT_END;
                let at = [x, if follows { 0.0 } else { y }];
                app.part_mut::<Reading>().scroll(&message, &nth, at);
            }
        })
    }

    /// Puts what the block `id` scrolls in where the reader left it. Drawn once
    /// the block is whole: up to there its newest line was followed, which is no
    /// place of theirs.
    pub fn placed(&self, id: &str) -> El {
        let (key, message, nth) = (scroller(id), self.message.to_string(), nth(id).to_string());
        el().key(format!("{id}/placed"))
            .pin(Some(0.0), Some(0.0), None, None)
            .on_mount(move |app: &mut App, tx: &mut Tx| {
                let left = app.part_mut::<Reading>().scrolled(&message, &nth);
                let [x, y] = left.unwrap_or_default();
                tx.scroll_to_instant(key.clone(), x, y);
                tx.live_only();
            })
    }
}

/// What the list item `e` is numbered, where it would be `at` by its place.
fn numbered(e: &Element, at: i64) -> i64 {
    e.attr("value").and_then(|v| v.trim().parse().ok()).unwrap_or(at)
}

/// Sets blocks one under another, two margins that meet becoming the larger.
pub fn stack(blocks: Vec<Block>) -> Stack {
    let mut out = Stack {
        rows: Vec::with_capacity(blocks.len()),
        top: 0.0,
        bottom: 0.0,
    };
    for (i, block) in blocks.into_iter().enumerate() {
        if i == 0 {
            out.top = block.top;
            out.rows.push(block.el);
        } else {
            out.rows.push(block.el.mt(out.bottom.max(block.top)));
        }
        out.bottom = block.bottom;
    }
    out
}

impl<'d, 'a> Flow<'d, 'a> {
    fn new(draw: &'d Draw<'a>, spot: In, copy: Copying) -> Flow<'d, 'a> {
        Flow {
            draw,
            run: Run::default(),
            blocks: Vec::new(),
            spot,
            copy,
            wraps: Vec::new(),
        }
    }

    /// Draws `kids` inside a link or inline code, which holds on past any
    /// picture that breaks the line in two.
    fn wrapped(&mut self, kind: Wrapping, kids: &[Node], ink: Ink) {
        let start = self.run.at();
        self.wraps.push(Wrap { start, kind });
        self.nodes(kids, ink);
        if let Some(wrap) = self.wraps.pop() {
            wrap.put(&mut self.run);
        }
    }

    fn nodes(&mut self, nodes: &[Node], ink: Ink) {
        for (i, node) in nodes.iter().enumerate() {
            match node {
                Node::Text(t) => self.run.push(t, &ink),
                // Streamdown draws an item's paragraphs inline, so the first sits by its
                // marker. Those after it are blocks: `[&_li>p~p]:mt-2`.
                Node::El(e) if e.tag == "p" && self.spot == In::Item && nodes[..i].iter().any(|n| n.is("p")) => {
                    self.close(ink);
                    let kids = self.draw.flow(&e.kids, ink, In::Line, self.copy);
                    self.push(kids, 8.0, 0.0);
                }
                Node::El(e) if e.tag == "p" && self.spot == In::Item => {
                    // The line end between two paragraphs is all that parts them.
                    self.nodes(&e.kids, ink);
                    if i + 1 < nodes.len() {
                        self.run.push(" ", &ink);
                    }
                }
                // Streamdown draws a `<pre>` holding anything but code as what it holds.
                Node::El(e) if e.tag == "pre" && !is_fence(e) => self.nodes(&e.kids, ink),
                Node::El(e) if is_block(&e.tag) => {
                    self.close(ink);
                    self.block(e, ink);
                }
                Node::El(e) => self.inline(e, ink),
                Node::Path { path, line, face, kids } => self.path(path, *line, *face, kids, ink),
                Node::Picture { .. } | Node::Pictures(_) if self.draw.words => {}
                Node::Picture { path, alt } => self.local(path, alt, ink),
                Node::Pictures(kids) => {
                    self.close(ink);
                    let row = self.gallery(kids);
                    self.blocks.push(Block::new(row, 12.0, 12.0));
                }
            }
        }
    }

    /// Ends the line being gathered and makes a block of it.
    fn close(&mut self, ink: Ink) {
        for wrap in self.wraps.iter_mut().rev() {
            wrap.put(&mut self.run);
            wrap.start = 0;
        }
        let run = std::mem::take(&mut self.run);
        if run.is_empty() {
            return;
        }
        let draw = self.draw;
        let copy = self.copy;
        let text = move |run: Run, first: bool, after: Option<u8>| {
            let e = linked(run.build(draw.font, ink.color, ink.align, draw.look), &draw.whose).w_full();
            let before = u8::from(first);
            let e = match copy {
                Copying::Paragraph => e.copy_breaks(before, after.unwrap_or(2)),
                Copying::Line => e.copy_breaks(before, after.unwrap_or(1)),
                Copying::Cell { first: true } => e.copy_breaks(1, 0),
                Copying::Cell { first: false } => e.copy_breaks(0, 0).copy_prefix("\t"),
            };
            if draw.streaming { e.wrap_greedy() } else { e }
        };
        let name = draw.names.next();
        let place = draw.place.get();
        // How wide a cell comes to be is not known yet.
        let cuts = match place.cell {
            true => Vec::new(),
            false => pieces::cuts(&run, draw.font, place.room),
        };
        // One that wraps asks for all the room there is.
        let wraps = cuts.iter().any(|at| !run.breaks_at(*at));
        draw.widen(|| {
            if wraps {
                place.room
            } else {
                run.natural_width(draw.font)
            }
        });
        if cuts.is_empty() {
            let e = text(run, true, None).key(format!("{name}/0"));
            return self.blocks.push(Block::new(e, 0.0, 0.0));
        }
        let count = cuts.len();
        for (i, (run, ends)) in run.cut(&cuts).into_iter().enumerate() {
            let mut hash = DefaultHasher::new();
            run.stamp(0..run.at(), &mut hash);
            (draw.stamp(ink), ends, i == count).hash(&mut hash);
            let after = (i < count).then_some(u8::from(ends));
            let e = draw.piece(format!("{name}/{i}"), Some(hash.finish()), || text(run, i == 0, after));
            self.blocks.push(Block::new(e, 0.0, 0.0));
        }
    }

    /// The room every child of the message itself leaves under it.
    fn root_gap(&self) -> f32 {
        if self.spot == In::Root { GAP } else { 0.0 }
    }

    fn block(&mut self, e: &Element, ink: Ink) {
        let draw = self.draw;
        let c = &draw.look.c;
        let ink = Ink {
            align: match e.attr("align") {
                Some("center") => Align::Center,
                Some("right") => Align::End,
                Some("left") => Align::Start,
                _ => ink.align,
            },
            ..ink
        };
        match e.tag.as_str() {
            "p" => {
                if let Some(src) = lone_picture(e) {
                    // Streamdown takes a paragraph from round a picture on its own.
                    let blocks = draw.flow(std::slice::from_ref(src), ink, self.spot, self.copy);
                    return self.blocks.extend(blocks);
                }
                let (below, copy) = (self.root_gap(), self.copy);
                self.push(draw.flow(&e.kids, ink, In::Line, copy), 0.0, below);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let (top, bottom) = match e.tag.as_str() {
                    "h1" | "h2" => (16.0, 8.0),
                    "h3" => (12.0, 6.0),
                    _ => (24.0, 8.0),
                };
                if e.attr("class") == Some("sr-only") {
                    return;
                }
                let ink = Ink { weight: 600.0, ..ink };
                let level = e.tag.as_bytes()[1] - b'0';
                let stack = stack(draw.flow(&e.kids, ink, In::Line, Copying::Line));
                let heading = col().w_full().role("heading").level(level.into()).children(stack.rows);
                self.blocks.push(Block::new(heading, top, bottom));
            }
            "ul" | "ol" => self.list(e, ink),
            "li" => {
                let item = self.item(e, None, ink);
                self.blocks.push(Block::new(item, 0.0, 0.0));
            }
            "blockquote" => {
                let ink = Ink {
                    color: c.muted_foreground,
                    ..ink
                };
                let place = draw.place.get();
                let place = Place {
                    room: place.room - 24.0,
                    indent: place.indent + 24.0,
                    ..place
                };
                let stack = stack(draw.within(place, || draw.flow(&e.kids, ink, In::Other, Copying::Paragraph)));
                let line = fade(c.muted_foreground, 0.3);
                let quote = col()
                    .w_full()
                    .role("blockquote")
                    .border_sides([0.0, 0.0, 0.0, 4.0], line)
                    .pl(20.0)
                    .children(stack.rows);
                self.blocks
                    .push(Block::new(quote, stack.top.max(GAP), stack.bottom.max(GAP)));
            }
            "hr" => {
                let rule = el().w_full().h(1.0).fill(c.border).role("separator");
                self.blocks.push(Block::new(rule, 24.0, 24.0));
            }
            "pre" => {
                let (code, lang) = code_of(e);
                let card = draw.code(&code, lang.as_deref());
                self.blocks.push(Block::new(card, GAP, GAP));
            }
            "table" => {
                let table = draw.table(e, ink);
                self.blocks.push(Block::new(table, GAP, GAP));
            }
            "details" => self.fold(e, ink),
            // `div`, `section`, a definition list: no look of their own.
            _ => {
                let below = self.root_gap();
                self.push(draw.flow(&e.kids, ink, In::Other, self.copy), 0.0, below);
            }
        }
    }

    /// Adds what a plain container holds, whose margins run out through its own.
    fn push(&mut self, blocks: Vec<Block>, top: f32, bottom: f32) {
        let first = self.blocks.len();
        self.blocks.extend(blocks);
        if self.blocks.len() == first {
            return;
        }
        let open = &mut self.blocks[first];
        open.top = open.top.max(top);
        if let Some(last) = self.blocks.last_mut() {
            last.bottom = last.bottom.max(bottom);
        }
    }

    fn list(&mut self, e: &Element, ink: Ink) {
        let ordered = e.tag == "ol";
        let count = e.kids.iter().filter(|n| n.is("li")).count() as i64;
        let number = |name| e.attr(name).and_then(|n| n.trim().parse::<i64>().ok());
        let back = e.attr("reversed").is_some();
        let mut at = number("start").unwrap_or(if back { count } else { 1 });
        let draw = self.draw;
        let place = draw.place.get();
        let room = if place.item { place.room - 24.0 } else { place.room };
        let inside = Place {
            room,
            item: true,
            indent: place.indent + if place.item { 24.0 } else { 0.0 },
            ..place
        };
        let mut rows = Vec::new();
        for group in e.kids.chunks(GROUP) {
            let first = at;
            for value in group.iter().filter_map(Node::el).filter(|e| e.tag == "li") {
                at = numbered(value, at).saturating_add(if back { -1 } else { 1 });
            }
            let version = draw.steady_all(group).then(|| {
                let mut hash = DefaultHasher::new();
                (draw.stamp(ink), group, ordered, back, first).hash(&mut hash);
                hash.finish()
            });
            rows.push(draw.asking_piece(draw.names.next(), version, || {
                let mut at = first;
                let mut items = Vec::with_capacity(group.len());
                for node in group {
                    let Some(item) = node.el() else { continue };
                    if item.tag != "li" {
                        let other = draw.flow(std::slice::from_ref(node), ink, In::Other, Copying::Line);
                        items.extend(other.into_iter().map(|b| b.el));
                        continue;
                    }
                    at = numbered(item, at);
                    items.push(draw.within(inside, || self.item(item, Some(ordered.then_some(at)), ink)));
                    at = at.saturating_add(if back { -1 } else { 1 });
                }
                col().w_full().children(items)
            }));
        }
        let list = col().w_full().role("list").children(rows);
        let below = self.root_gap();
        self.blocks
            .push(Block::new(if place.item { list.pl(24.0) } else { list }, 0.0, below));
    }

    /// One item. `marker` is its number, or a bullet's `None`.
    fn item(&self, e: &Element, marker: Option<Option<i64>>, ink: Ink) -> El {
        let draw = self.draw;
        let mut flow = Flow::new(draw, In::Item, Copying::Line);
        match marker {
            Some(Some(n)) => flow.run.mark(&format!("{n}.\u{a0}"), &ink),
            Some(None) => {
                let (dot, room) = (ink.size * DISC, ink.size * DISC_ROOM);
                let disc = row()
                    .items_center()
                    .child(el().w(dot).h(dot).radius(dot / 2.0).fill(ink.color));
                flow.run.bullet((room, ink.size * DISC_TALL), disc);
            }
            None => {}
        }
        flow.nodes(&e.kids, ink);
        flow.close(ink);
        let stack = stack(flow.blocks);
        // The item's own padding holds its children's margins in.
        col()
            .w_full()
            .role("listitem")
            .pt(4.0 + stack.top)
            .pb(4.0 + stack.bottom)
            .children(stack.rows)
    }

    /// `<details>`: shut until pressed, unless its author left it open.
    fn fold(&mut self, e: &Element, ink: Ink) {
        let draw = self.draw;
        let id = draw.next();
        let by_default = e.attr("open").is_some();
        let open = draw.reading.map_or(by_default, |r| r.is_open(&id, by_default));
        let at = e.kids.iter().position(|n| n.is("summary"));
        let own = [Node::Text("Details".into())];
        let head = at.and_then(|i| e.kids[i].el()).map_or(&own[..], |s| &s.kids);
        let mut flow = Flow::new(draw, In::Other, Copying::Line);
        let side = ink.size * TRIANGLE;
        let mark = crate::file_link::triangle(side, open, ink.color);
        flow.run.bullet((ink.size * TRIANGLE_ROOM, side), mark);
        flow.nodes(head, ink);
        flow.close(ink);
        let turn = id.clone();
        let summary = col()
            .key(format!("{id}/summary"))
            .w_full()
            .role("button")
            .expanded(open)
            .children(stack(flow.blocks).rows)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.part_mut::<Reading>().turn(&turn);
                opens(app, tx);
            });
        let mut blocks = vec![Block::new(ui_kit::focus_ring(draw.look, summary), 0.0, 0.0)];
        // Counted whether or not it is drawn, or opening one would rename the next.
        let mut rest = e.kids.clone();
        if let Some(at) = at {
            rest.remove(at);
        }
        let body = draw.flow(&rest, ink, In::Other, Copying::Paragraph);
        if open {
            blocks.extend(body);
        }
        // Its own box, or opening it would move what stands below it along.
        let (stack, below) = (stack(blocks), self.root_gap());
        let fold = col().key(id).w_full().children(stack.rows);
        self.blocks.push(Block::new(fold, stack.top, stack.bottom.max(below)));
    }

    fn inline(&mut self, e: &Element, ink: Ink) {
        if e.tag == "a" && self.draw.swaps.is_some() && self.swapped(e.attr("href"), &link_name(e), false, ink) {
            return;
        }
        let c = &self.draw.look.c;
        let small = 14.0 / type_::CHAT.size * self.draw.font.size;
        let inside = match e.tag.as_str() {
            "br" => return self.run.line_break(),
            "img" => return self.web(e, ink),
            "input" => return self.checkbox(e.attr("checked").is_some()),
            "rp" | "source" => return,
            "strong" => Ink { weight: 600.0, ..ink },
            "b" => Ink {
                weight: if ink.weight < 600.0 { 700.0 } else { 900.0 },
                ..ink
            },
            "em" | "i" | "var" => Ink { slant: true, ..ink },
            "del" | "s" | "strike" => Ink { struck: true, ..ink },
            "ins" => Ink { under: true, ..ink },
            "code" => Ink {
                mono: true,
                code: true,
                size: type_::CODE.size,
                ..ink
            },
            "kbd" | "samp" | "tt" => Ink { mono: true, ..ink },
            "sup" => Ink {
                size: small,
                lift: small * 0.5,
                ..ink
            },
            "sub" => Ink {
                size: small,
                lift: small * -0.25,
                ..ink
            },
            "a" if self.draw.plain => ink,
            "a" => {
                let words = e.kids.iter().map(Node::text).collect::<String>();
                let written = matches!(e.kids.as_slice(), [Node::Text(_)]) && is_address(&words);
                Ink {
                    color: c.primary,
                    weight: 500.0,
                    breaks: written,
                    ..ink
                }
            }
            "q" => {
                self.run.push("“", &ink);
                self.nodes(&e.kids, ink);
                return self.run.push("”", &ink);
            }
            _ => ink,
        };
        match e.tag.as_str() {
            "a" => {
                let link = Wrapping::Link {
                    id: url_id(e.attr("href").unwrap_or_default()),
                    help: e.attr("title").map(str::to_string),
                    line: match self.draw.plain {
                        true => Underline::Never,
                        false => Underline::Always(c.primary),
                    },
                };
                self.wrapped(link, &e.kids, inside);
            }
            "code" => {
                let chip = SpanBox::new().bg(c.muted).pad(6.0).pad_y(2.0, 2.0).radius(4.0);
                self.wrapped(Wrapping::Chip(chip), &e.kids, inside);
            }
            _ => self.nodes(&e.kids, inside),
        }
    }

    fn checkbox(&mut self, done: bool) {
        let tick = crate::file_link::checkbox(self.draw.look, done);
        self.run.slot((13.0, 13.0), InlineAlign::Baseline, tick);
    }

    fn path(&mut self, path: &str, line: Option<u32>, face: Face, kids: &[Node], ink: Ink) {
        let draw = self.draw;
        let c = &draw.look.c;
        let resolved = draw.absolute(path);
        let start = self.run.at();
        let mention = Kind::Mention.color().map_or(ink.color, |name| draw.look.var(name));
        let mut inside = ink;
        match face {
            Face::Prose => inside.color = mention,
            Face::Link if resolved.is_some() => (inside.color, inside.weight) = (c.primary, 500.0),
            _ => {}
        }
        self.nodes(kids, inside);
        let label: String = kids.iter().map(Node::text).collect();
        if face == Face::Prose {
            let read = label
                .strip_prefix('@')
                .filter(|l| l.starts_with(path))
                .unwrap_or(&label);
            let locator = read.strip_prefix(path).unwrap_or_default();
            let name = name_of(path);
            self.run.face(start, format!("@{name}{locator}"));
        }
        let Some(path) = resolved else { return };
        let line_of = match face {
            Face::Link => Underline::Always(inside.color),
            _ => Underline::OnHover(inside.color),
        };
        self.run
            .link(start, file_id(&path, line), Some(split(&path).1.into()), line_of);
        match draw.shows(&path) {
            Some(MediaKind::Image) => drop(self.proof(&path, "", ink)),
            Some(MediaKind::Video) => self.film(&path, ink),
            None => {}
        }
    }

    /// The recording at `path`, played under the text that names it.
    fn film(&mut self, path: &str, ink: Ink) {
        let draw = self.draw;
        let key = draw.next_picture();
        let (items, at) = draw.beside(path, name_of(path), true);
        if draw.whose.local {
            draw.ask(Ask::Film(path.into()));
        }
        // The words that name one stay a line of their own till there is one.
        let app = draw.app.filter(|_| draw.plays(path));
        let player = app.and_then(|app| app.draw(Spot::Player(&key, &items, at)));
        if let Some(player) = player {
            self.close(ink);
            draw.widen(|| draw.room());
            self.blocks.push(Block::new(player, 0.0, 0.0));
        }
    }

    /// A local picture an author placed, or its words where there is none to show.
    fn local(&mut self, path: &str, alt: &str, ink: Ink) {
        let words = if alt.is_empty() { path } else { alt };
        let muted = Ink {
            color: self.draw.look.c.muted_foreground,
            ..ink
        };
        let found = self.draw.absolute(path);
        if !found.is_some_and(|found| self.proof(&found, alt, ink)) {
            self.run.push(words, &muted);
        }
    }

    /// Puts the picture at `path` under the text that names it, which it parts
    /// from the rest only once it is in. False where there is none to show.
    fn proof(&mut self, path: &str, alt: &str, ink: Ink) -> bool {
        let draw = self.draw;
        let key = draw.next_picture();
        let set = draw.beside(path, name_of(path), false);
        draw.ask_file(path);
        let (size, layers) = match draw.picture(path) {
            Come::In(size, layers) => (size, layers),
            Come::Failed => return false,
            Come::Reading => return true,
        };
        self.close(ink);
        let size = fit(size, (draw.room() - 2.0, 288.0));
        draw.widen(|| size.0 + 2.0);
        let picture = framed(layers.as_ref(), size, radius::XL, draw.look);
        let picture = ui_pictures::placed(picture, &key, &Picture::file(path), ROOM).key(key);
        let picture = draw.opens(picture, set, name_of(path), alt.into());
        self.blocks.push(Block::new(row().w_full().child(picture), 6.0, 0.0));
        true
    }

    /// Pictures side by side.
    fn gallery(&self, kids: &[Node]) -> El {
        let draw = self.draw;
        let mut wide = 0.0;
        let tiles = kids.iter().filter_map(|node| {
            let (src, alt, file) = match node {
                Node::Picture { path, alt } => (draw.absolute(path), alt.clone(), Some(path)),
                Node::El(e) => (
                    e.attr("src").map(str::to_string),
                    e.attr("alt").unwrap_or_default().to_string(),
                    None,
                ),
                _ => return None,
            };
            let words = match file {
                Some(path) if alt.is_empty() => path.clone(),
                _ => alt.clone(),
            };
            let missing = || match file {
                Some(_) => text(words.clone()).font(draw.font).color(draw.look.c.muted_foreground),
                None => self.unavailable(),
            };
            let key = draw.next_picture();
            let Some(src) = src else {
                return Some(missing().key(key));
            };
            if src == INCOMPLETE {
                return Some(self.arriving().w(192.0).h(96.0).my(16.0).key(key));
            }
            let come = match file {
                Some(_) => {
                    draw.ask_file(&src);
                    draw.picture(&src)
                }
                None => draw.web_picture(&src, Ask::Picture),
            };
            let name = match file {
                Some(path) => name_of(path),
                None if alt.is_empty() => "image",
                None => &alt,
            };
            let set = draw.beside(&src, name, false);
            let tile = match come {
                Come::In(size, layers) => {
                    let size = fit(size, (draw.room().min(576.0) - 2.0, 286.0));
                    wide += size.0 + 8.0;
                    let picture = framed(layers.as_ref(), size, radius::LG, draw.look).group_opacity(1.0, 0.9);
                    let of = match file {
                        Some(_) => Picture::file(src.as_str()),
                        None => Picture::url(&src),
                    };
                    let picture = ui_pictures::placed(picture, &key, &of, ROOM);
                    let picture = draw.opens(picture, set, name, alt.clone());
                    col().max_w_full().hover_group().child(picture)
                }
                Come::Failed => missing(),
                Come::Reading => el(),
            };
            Some(tile.key(key))
        });
        let tiles = tiles.collect::<Vec<_>>();
        draw.widen(|| wide - 6.0);
        row().w_full().flex_wrap().gap(6.0).items_start().children(tiles)
    }

    /// A picture off the web, in the line it was written in.
    fn web(&mut self, e: &Element, ink: Ink) {
        let src = e.attr("src").unwrap_or_default();
        if self.swapped(Some(src), e.attr("alt").unwrap_or_default(), true, ink) {
            return;
        }
        if self.draw.words {
            return;
        }
        if self.draw.plain {
            return self.bare(e, src, ink);
        }
        let look = self.draw.look;
        let key = self.draw.next_picture();
        if src == INCOMPLETE {
            let margin = self.picture_margin();
            return self.stand((192.0, 96.0), self.arriving(), margin);
        }
        self.draw.fits.set(true);
        let come = self.draw.web_picture(src, Ask::Whole);
        let Come::In(size, Some(layers)) = come else {
            if matches!(come, Come::Failed) {
                if self.spot != In::Line {
                    self.close(ink);
                    return self.blocks.push(Block::new(self.unavailable(), 0.0, 0.0));
                }
                let note = Ink {
                    size: type_::XS.size,
                    color: look.c.muted_foreground,
                    ..ink
                };
                self.run.push("Image not available", &note);
            }
            return;
        };
        let size = self.sized(e, size);
        let margin = self.picture_margin();
        let alt = e.attr("alt").unwrap_or_default().to_string();
        let picture = el().key(key.clone()).radius(radius::LG).label(alt);
        let picture = layers.on(picture, None, radius::LG);
        let picture = self.pressable(picture);
        self.stand(size, self.savable(picture, src, &key), margin);
    }

    /// A picture off the web as a page draws one it gives no style: on a line of its
    /// own, no wider than its room. One that did not load is its words.
    fn bare(&mut self, e: &Element, src: &str, ink: Ink) {
        let key = self.draw.next_picture();
        let alt = e.attr("alt").unwrap_or_default();
        match self.draw.web_picture(src, Ask::Whole) {
            Come::In(size, Some(layers)) => {
                let picture = el().w_full().max_w(size.0).aspect_ratio(size.0 / size.1);
                let picture = layers.on(picture.key(key).label(alt), None, 0.0);
                let picture = self.pressable(picture);
                self.close(ink);
                self.draw.widen(|| size.0);
                self.push(
                    vec![Block::new(row().w_full().child(picture), 0.0, 0.0)],
                    0.0,
                    self.root_gap(),
                );
            }
            Come::Failed if !alt.is_empty() => {
                self.close(ink);
                self.run.push(alt, &ink);
                self.close(ink);
            }
            _ => {}
        }
    }

    /// Puts what the caller draws for `url` on a line of its own, if it does.
    fn swapped(&mut self, url: Option<&str>, name: &str, picture: bool, ink: Ink) -> bool {
        let (Some(app), Some(swaps), Some(url)) = (self.draw.app, self.draw.swaps, url) else {
            return false;
        };
        let key = format!("{}/swap/{}", self.draw.key, self.draw.shown.get());
        let Some((e, wide)) = swaps(app, key, Named { url, name, picture }) else {
            return false;
        };
        self.draw.shown.set(self.draw.shown.get() + 1);
        self.close(ink);
        self.draw.widen(|| wide);
        // Tailwind's `my-1`, in place of what a message keeps under its children.
        self.blocks.push(Block::new(e, 4.0, 4.0));
        true
    }

    /// A picture in a sentence sits flush; one between blocks keeps its room.
    fn picture_margin(&self) -> f32 {
        if self.spot == In::Line { 0.0 } else { GAP }
    }

    /// Where a picture still being written will be.
    fn arriving(&self) -> El {
        el().radius(radius::LG).fill(self.draw.look.c.muted).cycle(PULSE)
    }

    /// In place of a web picture that did not load.
    fn unavailable(&self) -> El {
        let color = self.draw.look.c.muted_foreground;
        let ink = Ink {
            size: type_::XS.size,
            ..Ink::new(self.draw.font, color)
        };
        let mut note = Run::default();
        note.push("Image not available", &ink);
        col()
            .py(GAP)
            .child(note.build(self.draw.font, color, Align::Start, self.draw.look))
    }

    /// Stands `picture` in the line with `margin` over and under it.
    fn stand(&mut self, size: (f32, f32), picture: El, margin: f32) {
        let align = if margin > 0.0 {
            InlineAlign::Baseline
        } else {
            InlineAlign::Middle
        };
        let held = col().py(margin).child(picture.w(size.0).h(size.1));
        self.run.slot((size.0, size.1 + 2.0 * margin), align, held);
    }

    /// `picture`, going where the link round it goes.
    fn pressable(&self, picture: El) -> El {
        let link = self.wraps.iter().rev().find_map(|wrap| match &wrap.kind {
            Wrapping::Link { id, help, .. } => Some((id.clone(), help.clone())),
            Wrapping::Chip(_) => None,
        });
        let Some((id, help)) = link else {
            return picture.role("img");
        };
        let whose = self.draw.whose.clone();
        let picture = match help {
            Some(help) => picture.help(help),
            None => picture,
        };
        picture
            .role("link")
            .cursor(rune::Cursor::Pointer)
            .on_press(move |app: &mut App, tx: &mut Tx| follow(app, &whose, &id, tx))
    }

    /// How large `e` asks its picture to be, no wider than its room.
    fn sized(&self, e: &Element, natural: (f32, f32)) -> (f32, f32) {
        let room = self.draw.room();
        let wide = e.attr("width").map(str::trim).and_then(|w| match w.strip_suffix('%') {
            // A share of the box round it, which is no wider than the picture.
            Some(share) => share.parse::<f32>().ok().map(|n| natural.0.min(room) * n / 100.0),
            None => w.trim_end_matches("px").parse().ok(),
        });
        let width = wide.unwrap_or(natural.0).min(room).max(1.0);
        (width, width * natural.1 / natural.0.max(1.0))
    }

    /// `picture` with what the pointer brings up on it: a shade, and a button
    /// to save it.
    fn savable(&self, picture: El, src: &str, key: &str) -> El {
        let c = &self.draw.look.c;
        let shade = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(radius::LG)
            .fill(Color::BLACK.alpha(0.1))
            .group_opacity(0.0, 1.0);
        let src = src.to_string();
        let button = ui_kit::shadows(row(), ui_kit::SHADOW_SM)
            .key(format!("{key}/save"))
            .pin(None, None, Some(8.0), Some(8.0))
            .w(32.0)
            .h(32.0)
            .items_center()
            .justify_center()
            .radius(radius::MD)
            .border(1.0, c.border)
            .fill(fade(c.background, 0.9))
            .hover_fill(c.background)
            .backdrop_blur(8.0)
            .role("button")
            .label("Download image")
            .help("Download image")
            .cursor(rune::Cursor::Pointer)
            .group_opacity(0.0, 1.0)
            .group_motion(Curve::ease_in_out(0.2), Curve::ease_in_out(0.2))
            .child(rune::icon(&ui_icons::lucide::DOWNLOAD, 14.0).color(c.foreground))
            // React does this too where it can't save the bytes itself.
            .on_press(move |app: &mut App, tx: &mut Tx| open_url(app, &src, true, tx));
        picture.hover_group().child(shade).child(button)
    }
}

/// remend's stand-in address for a picture still being written.
const INCOMPLETE: &str = "streamdown:incomplete-image";

/// Tailwind's `animate-pulse`, its easing in four straight pieces a side.
const PULSE: Cycle = Cycle {
    period: 2.0,
    phase: 0.0,
    stops: &[
        (0.0, 1.0),
        (0.125, 0.89),
        (0.25, 0.75),
        (0.375, 0.61),
        (0.5, 0.5),
        (0.625, 0.61),
        (0.75, 0.75),
        (0.875, 0.89),
        (1.0, 1.0),
    ],
    still: 1.0,
    fps: Cycle::DISPLAY_RATE,
};

/// A bullet's dot and the room it takes, a fold's triangle and its own, all in
/// shares of the text's size, as a browser draws them.
const DISC: f32 = if cfg!(windows) { 0.333 } else { 0.367 };
const DISC_ROOM: f32 = if cfg!(windows) { 1.367 } else { 1.0 };
/// Twice how far its middle stands over the line's foot.
const DISC_TALL: f32 = if cfg!(windows) { 0.66 } else { 0.633 };
const TRIANGLE: f32 = 0.667;
const TRIANGLE_ROOM: f32 = 1.06;

/// A picture `size` large with a line round it, or its place until it is in.
fn framed(layers: Option<&Layers>, size: (f32, f32), radius: f32, look: &Theme) -> El {
    let inner = el().w_full().aspect_ratio(size.0 / size.1).radius(radius - 1.0);
    let inner = match layers {
        Some(layers) => layers.on(inner, None, radius - 1.0),
        None => inner.fill(look.c.muted),
    };
    col()
        .w(size.0 + 2.0)
        .max_w_full()
        .padding(1.0)
        .radius(radius)
        .border(1.0, look.c.border)
        .child(inner)
}

fn shown(path: &str, video: bool) -> Shown {
    Shown {
        src: path.into(),
        name: name_of(path).into(),
        video,
    }
}

fn name_of(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

fn fit(size: (f32, f32), room: (f32, f32)) -> (f32, f32) {
    let share = (room.0 / size.0).min(room.1 / size.1).min(1.0);
    (size.0 * share, size.1 * share)
}

/// Whether a link's words are its own address.
fn is_address(words: &str) -> bool {
    let start = |p: &str| words.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    start("http://") || start("https://") || start("www.")
}

/// The one picture a paragraph holds and nothing else.
fn lone_picture(e: &Element) -> Option<&Node> {
    match e.kids.as_slice() {
        [one] if one.is("img") => Some(one),
        _ => None,
    }
}

/// What a link is called: its text where it holds nothing else, or its address.
fn link_name(e: &Element) -> String {
    match e.kids.as_slice() {
        [Node::Text(words)] => words.to_string(),
        _ => e.attr("href").unwrap_or_default().to_string(),
    }
}

/// Whether a `<pre>` holds code and nothing beside it.
fn is_fence(e: &Element) -> bool {
    matches!(e.kids.as_slice(), [one] if one.is("code"))
}

/// The code `nodes` end in.
fn last_code(nodes: &[Node]) -> Option<String> {
    let last = nodes.iter().rfind(|n| !n.is_blank())?.el()?;
    if last.tag == "pre" && is_fence(last) {
        return Some(code_of(last).0);
    }
    last_code(&last.kids)
}

/// The code in a `<pre>` and the language it says it is.
fn code_of(e: &Element) -> (String, Option<String>) {
    let code = e.kids.iter().find_map(|n| n.el().filter(|e| e.tag == "code"));
    let lang = code
        .and_then(|c| c.attr("class"))
        .and_then(|c| c.split_whitespace().find_map(|c| c.strip_prefix("language-")));
    (e.kids.iter().map(Node::text).collect(), lang.map(str::to_string))
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
