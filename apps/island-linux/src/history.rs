//! The pinned session's last turns, over the draft: the Mac island's
//! `IslandTranscript`. Only the rows in view are built, each measured once,
//! so a long transcript costs a frame no more than a short one.

use crate::markdown::{self, Block, Inline, Set};
use crate::panel::{ASIDE, BODY, INNER, MONO, Panel, RED, later, white};
use crate::pictures::{self, Picture, Size};
use crate::transcript::{self, Asker, Call, Queued, State, Turn};
use crate::{Island, icons, tools};
use gpui::{
    AnyElement, App, AvailableSpace, Context, Entity, FontStyle, FontWeight, Hsla, HighlightStyle, InteractiveText, ObjectFit, ScrollHandle, SharedString,
    StrikethroughStyle, StyledText, TextRun, WeakEntity, Window, canvas, div, img, point, prelude::*, px, rgb, size,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Turns shown, and how many more each reach for the top brings.
const PAGE: usize = 3;
/// The most the transcript may take of the panel before it scrolls.
const CAP: f32 = 240.;
/// How close to the top asks for more.
const NEAR: f32 = 24.;
/// Between turns, and between what one turn draws.
const TURN: f32 = 14.;
const GAP: f32 = 8.;
/// A thumbnail in the transcript, and in the viewer's strip.
const THUMB: u32 = 44;
const STRIP: u32 = 32;
/// The box a message's own picture is fitted into, and one over the card.
const PICTURE: (u32, u32) = (200, 120);
const LARGE: Size = Size::Fit(INNER as u32, 420);
/// Between two pictures in the viewer.
const BESIDE: f32 = 8.;
/// A table's cell: its padding, and the narrowest a column wraps to.
const CELL: (f32, f32) = (10., 6.);
const NARROWEST: f32 = 72.;
/// Body type's line, and code's.
const LINE: f32 = 17.;
const CODE: (f32, f32) = (11., 15.);
/// The accent SwiftUI draws a link in on a dark window.
const LINK: u32 = 0x0a84ff;
/// One sweep of the light across a live line, and how often it moves.
const SWEEP: f32 = 2.;
const TICK: Duration = Duration::from_millis(33);

/// Text with its marks as GPUI takes them.
struct Rich {
    text: SharedString,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    mono: Vec<(Range<usize>, SharedString)>,
    links: Vec<(Range<usize>, SharedString)>,
}

impl Rich {
    fn new(inline: Inline) -> Self {
        let mut cuts: Vec<usize> = inline.runs.iter().map(|(r, _)| r).chain(inline.links.iter().map(|(r, _)| r)).flat_map(|r| [r.start, r.end]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut styles = Vec::new();
        for pair in cuts.windows(2) {
            let within = |r: &Range<usize>| r.start <= pair[0] && pair[1] <= r.end;
            let set = inline.runs.iter().find(|(r, _)| within(r)).map(|(_, s)| *s);
            let link = inline.links.iter().any(|(r, _)| within(r));
            if set.is_none() && !link {
                continue;
            }
            let set = set.unwrap_or(Set::default());
            styles.push((
                pair[0]..pair[1],
                HighlightStyle {
                    color: link.then(|| rgb(LINK).into()),
                    font_weight: set.bold.then_some(FontWeight::BOLD),
                    font_style: set.italic.then_some(FontStyle::Italic),
                    strikethrough: set.strike.then(|| StrikethroughStyle { thickness: px(1.), color: None }),
                    ..Default::default()
                },
            ));
        }
        let mono = inline.runs.iter().filter(|(_, s)| s.code).map(|(r, _)| (r.clone(), MONO.into())).collect();
        Self { text: inline.text, styles, mono, links: inline.links }
    }

    fn of(s: &str) -> Rc<Self> {
        Rc::new(Self::new(markdown::inline(s)))
    }

    fn text(&self) -> StyledText {
        StyledText::new(self.text.clone()).with_highlights(self.styles.iter().cloned()).with_font_family_overrides(self.mono.iter().cloned())
    }

    /// Its width on one line, in `weight`.
    fn width(&self, weight: FontWeight, window: &Window) -> f32 {
        let mut base = window.text_style();
        base.font_weight = weight;
        let mut runs: Vec<TextRun> = Vec::new();
        let mut at = 0;
        for (range, style) in &self.styles {
            runs.push(base.to_run(range.start - at));
            let mut run = base.clone().highlight(*style).to_run(range.len());
            if self.mono.iter().any(|(r, _)| r.start <= range.start && range.end <= r.end) {
                run.font.family = MONO.into();
            }
            runs.push(run);
            at = range.end;
        }
        runs.push(base.to_run(self.text.len() - at));
        runs.retain(|r| r.len > 0);
        let line: SharedString = self.text.replace('\n', " ").into();
        window.text_system().shape_line(line, px(BODY), &runs, None).width.as_f32()
    }
}

struct Code {
    lines: Vec<SharedString>,
    width: f32,
    scroll: ScrollHandle,
}

struct Table {
    rows: Vec<Vec<Rc<Rich>>>,
    widths: Vec<f32>,
    scroll: ScrollHandle,
}

/// One line of the transcript, the unit that is measured and drawn.
#[derive(Clone)]
enum Kind {
    Loading,
    Earlier,
    /// A prompt's words, or a waiting one's, dimmed.
    Prompt { text: SharedString, queued: bool },
    Thumbs { images: Rc<[SharedString]>, right: bool },
    /// "3 tool calls · 1 message", which opens the task in Dray.
    Work(SharedString),
    Replied(Asker),
    Prose(Rc<Rich>),
    Heading(usize, Rc<Rich>),
    Quote(Rc<Rich>),
    Item { marker: SharedString, text: Rc<Rich>, indent: usize },
    Code(Rc<Code>),
    Rule,
    Row(Rc<Table>, usize),
    Image(SharedString),
    Failure(SharedString),
    /// Why nothing could be read, and Retry.
    Unread(SharedString),
    Call(Call),
    Working,
}

#[derive(Clone)]
struct Row {
    /// The room above it.
    gap: f32,
    /// What it is and says, so its height is measured once.
    key: u64,
    turn: usize,
    kind: Kind,
}

/// What holds still when the rows change: the end, a row and how far into it,
/// or the offset alone.
#[derive(Default)]
enum Hold {
    #[default]
    End,
    Row(u64, f32),
    Offset,
}

/// What the rows were built from.
#[derive(PartialEq)]
struct Stamp {
    rev: u64,
    queued: u64,
    busy: bool,
    bot: bool,
    paging: bool,
    count: usize,
    error: bool,
}

/// The transcript's images over the card, one in the middle.
struct Viewing {
    images: Rc<[SharedString]>,
    index: usize,
    /// Where the row of pictures slides from, and since when.
    from: f32,
    since: Instant,
    opened: Instant,
    /// The sideways swipe so far, whether it has stepped, and when it last moved.
    swiped: f32,
    stepped: bool,
    moved: Instant,
}

impl Viewing {
    /// Which picture is in the middle now, part of the way while it slides:
    /// SwiftUI's `.spring(duration: 0.35, bounce: 0.15)`.
    fn at(&self) -> (f32, bool) {
        let to = self.index as f32;
        let t = self.since.elapsed().as_secs_f32();
        if t > 0.8 || self.from == to {
            return (to, false);
        }
        let (speed, damping) = (std::f32::consts::TAU / 0.35, 0.85_f32);
        let swing = speed * (1. - damping * damping).sqrt();
        let left = (-damping * speed * t).exp() * ((swing * t).cos() + damping * speed / swing * (swing * t).sin());
        (to + (self.from - to) * left, true)
    }
}

/// The transcript as this visit shows it: how far back, where it is scrolled
/// and what has been measured. A session's own, dropped when another is picked.
#[derive(Default)]
pub struct History {
    session: String,
    count: usize,
    /// Turns held, shown or not, and whether the server has older ones.
    held: usize,
    older: bool,
    built: Option<Stamp>,
    rows: Vec<Row>,
    turns: Vec<SharedString>,
    heights: HashMap<u64, f32>,
    scroll: ScrollHandle,
    /// The furthest it scrolls, and where it sat, as of the last frame.
    furthest: f32,
    drawn_at: f32,
    near_top: bool,
    /// The turn on top when more were asked for, scrolled back to once they land.
    keep: Option<SharedString>,
    /// The way back down: whether it is wanted, and since when.
    away: Option<(bool, Instant)>,
    /// Scrolling back down on its own, from there.
    jump: Option<(Instant, f32)>,
    pictures: HashMap<(SharedString, Size), Picture>,
    viewing: Option<Viewing>,
    /// "Show earlier" is drawn, as everything fits.
    earlier: bool,
    held_at: Hold,
    ticking: bool,
    /// The desktop asked for less motion; `None` until it is read.
    still: Option<bool>,
}

/// What a row needs to be drawn and clicked.
struct Hand<'a> {
    island: &'a Entity<Island>,
    panel: WeakEntity<Panel>,
    session: &'a str,
    /// Drawn to learn its height: no ids, no motion, nothing that listens.
    measuring: bool,
    phase: Option<f32>,
}

fn hash(parts: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// Gathers rows, keying each on its turn, its place there and what it says.
struct Rows {
    list: Vec<Row>,
    turn: usize,
    id: SharedString,
    place: usize,
}

impl Rows {
    fn push(&mut self, gap: f32, says: impl Hash, kind: Kind) {
        self.place += 1;
        // The turn's first row stands clear of the turn above.
        let gap = if self.place > 1 { gap } else if self.list.is_empty() { 0. } else { TURN };
        let key = hash((&self.id, self.place, std::mem::discriminant(&kind), says));
        self.list.push(Row { gap, key, turn: self.turn, kind });
    }

    fn message(&mut self, text: &str, window: &Window) {
        for block in markdown::blocks(text) {
            match block {
                Block::Prose(s) => self.push(GAP, &s, Kind::Prose(Rich::of(&s))),
                Block::Heading(level, s) => self.push(GAP, (level, &s), Kind::Heading(level, Rich::of(&s))),
                Block::Quote(s) => self.push(GAP, &s, Kind::Quote(Rich::of(&s))),
                Block::Rule => self.push(GAP, (), Kind::Rule),
                Block::Image(url) => self.push(GAP, &url, Kind::Image(url.as_str().to_string().into())),
                Block::List(items) => {
                    for (n, item) in items.into_iter().enumerate() {
                        let gap = if n == 0 { GAP } else { 4. };
                        let kind = Kind::Item { marker: item.marker.clone().into(), text: Rich::of(&item.text), indent: item.indent };
                        self.push(gap, (&item.marker, &item.text, item.indent), kind);
                    }
                }
                Block::Code(s) => {
                    let lines: Vec<SharedString> = s.split('\n').map(|l| l.replace('\t', "    ").into()).collect();
                    let longest = lines.iter().max_by_key(|l| l.chars().count()).cloned().unwrap_or_default();
                    let width = shape(longest, window).width.as_f32();
                    self.push(GAP, &s, Kind::Code(Rc::new(Code { lines, width, scroll: ScrollHandle::new() })));
                }
                Block::Table(cells) => {
                    let says = hash(&cells);
                    let rows: Vec<Vec<Rc<Rich>>> = cells.iter().map(|r| r.iter().map(|c| Rich::of(c)).collect()).collect();
                    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
                    let ideal: Vec<f32> = (0..columns)
                        .map(|c| {
                            let wide = rows.iter().enumerate().filter_map(|(n, r)| Some(r.get(c)?.width(weight(n), window)));
                            wide.fold(0., f32::max).ceil() + 2. * CELL.0
                        })
                        .collect();
                    let table = Rc::new(Table { widths: columns_in(&ideal, INNER), rows, scroll: ScrollHandle::new() });
                    for n in 0..table.rows.len() {
                        self.push(if n == 0 { GAP } else { 0. }, (says, n), Kind::Row(table.clone(), n));
                    }
                }
            }
        }
    }

    fn prompt(&mut self, text: &SharedString, images: &[SharedString]) {
        if !images.is_empty() {
            self.push(GAP, images, Kind::Thumbs { images: images.into(), right: true });
        }
        if !text.is_empty() {
            self.push(4., text, Kind::Prompt { text: text.clone(), queued: false });
        }
    }

    /// The last message, under a line that opens the whole turn in Dray.
    fn settled(&mut self, turn: &Turn, replied: Option<&Vec<Asker>>, window: &Window) {
        if let Some(label) = turn.label() {
            self.push(GAP, &label, Kind::Work(label.clone().into()));
        }
        // The fold hides the calls, not what they showed.
        let pictures = turn.pictures();
        if !pictures.is_empty() {
            self.push(GAP, &pictures, Kind::Thumbs { images: pictures.as_slice().into(), right: false });
        }
        if let Some(replied) = replied {
            // Passed back to the bot that asked, so not said to the reader: the line alone.
            for to in replied {
                self.push(GAP, &to.bot, Kind::Replied(to.clone()));
            }
        } else if let Some(answer) = turn.last.as_ref().or_else(|| turn.newest()) {
            // An interrupted turn has no last words, so its newest message ends it.
            self.message(answer, window);
        }
        if let Some(failure) = &turn.failure {
            self.push(GAP, failure, Kind::Failure(failure.clone()));
        }
    }

    /// A running turn: the newest message over the latest call.
    fn live(&mut self, turn: &Turn, window: &Window) {
        if let Some(text) = turn.newest() {
            self.message(text, window);
        }
        match turn.latest_call() {
            Some(call) => self.push(GAP, (&call.name, &call.summary, call.state as u8), Kind::Call(call.clone())),
            None => self.push(GAP, (), Kind::Working),
        }
    }
}

fn weight(row: usize) -> FontWeight {
    if row == 0 { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }
}

/// Columns that fit a fair share keep their width; the rest split what is
/// left, no narrower than `NARROWEST`, past which the table scrolls.
fn columns_in(ideal: &[f32], room: f32) -> Vec<f32> {
    let mut widths = ideal.to_vec();
    let mut squeezed: Vec<usize> = (0..ideal.len()).collect();
    let mut left = room;
    while !squeezed.is_empty() {
        let share = left / squeezed.len() as f32;
        let (fits, rest): (Vec<usize>, Vec<usize>) = squeezed.iter().partition(|c| ideal[**c] <= share);
        if fits.is_empty() {
            for c in rest {
                widths[c] = share.max(NARROWEST.min(ideal[c]));
            }
            break;
        }
        left -= fits.iter().map(|c| ideal[*c]).sum::<f32>();
        squeezed = rest;
    }
    widths
}

/// One line of code, ready to paint.
fn shape(line: SharedString, window: &Window) -> gpui::ShapedLine {
    let mut style = window.text_style();
    style.font_family = MONO.into();
    style.color = white(0.85);
    let run = style.to_run(line.len());
    window.text_system().shape_line(line, px(CODE.0), &[run], None)
}

impl History {
    fn reset(&mut self, session: &str, window: &mut Window) {
        for (_, picture) in self.pictures.drain() {
            if let Picture::Ready(image) = picture {
                let _ = window.drop_image(image);
            }
        }
        *self = Self { session: session.into(), count: PAGE, ticking: self.ticking, still: self.still, ..Default::default() };
    }

    pub fn viewing(&self) -> bool {
        self.viewing.is_some()
    }

    pub fn stop_viewing(&mut self) {
        self.viewing = None;
    }

    /// ←/→ through the pictures, round the ends.
    pub fn step(&mut self, by: isize) {
        let Some(v) = &mut self.viewing else { return };
        let n = v.images.len() as isize;
        v.go((v.index as isize + by).rem_euclid(n) as usize);
    }

    /// The transcript, drawn for this frame; `None` where there is nothing to draw.
    pub fn draw(&mut self, island: &Entity<Island>, window: &mut Window, cx: &mut Context<Panel>) -> Option<AnyElement> {
        let session = {
            let i = island.read(cx);
            let up = i.transcript && i.flash.is_none() && !i.draft().list_shown && !i.avatar_only(cx) && i.card_up(cx).is_none();
            i.draft().session().filter(|_| up).unwrap_or_default().to_string()
        };
        if self.session != session {
            self.reset(&session, window);
        }
        if session.is_empty() {
            return None;
        }
        if crate::transcript_due(island.read(cx), &session) {
            let session = session.clone();
            later(island, cx, move |i, cx| crate::load_transcript(i, session, cx));
        }
        self.build(island, window, cx);
        if self.rows.is_empty() {
            return None;
        }

        let tops = self.tops();
        let total = tops.last().copied().unwrap_or(0.);
        let shown = total.min(CAP);
        let furthest = total - shown;
        self.place(island, &tops, furthest, window, cx);
        let at = self.drawn_at;
        let scrolls = furthest > 0.;

        let mut live = false;
        let in_view: Vec<usize> = (0..self.rows.len()).filter(|n| tops[*n + 1] > at && tops[*n] < at + shown).collect();
        for n in &in_view {
            let kind = self.rows[*n].kind.clone();
            match &kind {
                Kind::Thumbs { images, .. } => images.iter().for_each(|i| self.want(i, Size::Fill(THUMB), window, cx)),
                Kind::Image(url) => self.want(url, Size::Fit(PICTURE.0, PICTURE.1), window, cx),
                Kind::Working | Kind::Call(Call { state: State::Pending, .. }) => live = true,
                _ => {}
            }
        }
        let phase = live.then(|| self.sweep(cx)).flatten();
        let hand = Hand { island, panel: cx.weak_entity(), session: &session, measuring: false, phase };
        let rows: Vec<AnyElement> = in_view
            .iter()
            .map(|n| {
                let row = &self.rows[*n];
                div().absolute().left_0().w(px(INNER)).top(px(tops[*n] + row.gap)).child(self.row(row, &hand, window, cx)).into_any_element()
            })
            .collect();
        let list = div().relative().w_full().h(px(total)).flex_none().children(rows);
        if !scrolls {
            return Some(list.into_any_element());
        }
        let fade = div().absolute().top_0().left_0().right_0().h(px(28.)).bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(gpui::black(), 0.),
            gpui::linear_color_stop(gpui::black().opacity(0.), 1.),
        ));
        let down = self.way_down(furthest - at, window, cx);
        Some(
            div()
                .relative()
                .w_full()
                .h(px(shown))
                .child(div().id("transcript").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(list))
                .child(fade)
                .children(down)
                .into_any_element(),
        )
    }

    /// Joins the events into rows again, where anything they come from moved.
    fn build(&mut self, island: &Entity<Island>, window: &mut Window, cx: &mut Context<Panel>) {
        let (stamp, turns, replied, queued, error) = {
            let i = island.read(cx);
            let held = i.transcripts.get(&self.session);
            let stamp = Stamp {
                rev: held.map_or(0, |h| h.rev),
                queued: i.queued_rev,
                busy: i.session(&self.session).is_some_and(|s| s.status == "in_progress"),
                bot: i.bot(&self.session).is_some(),
                paging: held.is_some_and(|h| h.paging),
                count: self.count,
                error: held.is_some_and(|h| h.error.is_some()),
            };
            if self.built.as_ref() == Some(&stamp) {
                return;
            }
            let events = held.map(|h| h.events.as_slice()).unwrap_or_default();
            let (turns, replied) =
                if stamp.bot { transcript::bot_turns(events, stamp.busy) } else { (transcript::turns(events, stamp.busy), HashMap::new()) };
            self.older = held.is_some_and(|h| h.older.is_some());
            (stamp, turns, replied, i.queued.get(&self.session).cloned().unwrap_or_default(), held.and_then(|h| h.error.clone()))
        };
        let live = stamp.busy && turns.last().is_some_and(|t| !t.completed);
        self.held = turns.len();
        let shown = &turns[turns.len().saturating_sub(self.count)..];
        let mut rows = Rows { list: Vec::new(), turn: 0, id: "".into(), place: 0 };
        if stamp.paging {
            rows.push(0., (), Kind::Loading);
        }
        if let Some(why) = error.filter(|_| shown.is_empty()) {
            rows.push(0., &why, Kind::Unread(why.clone().into()));
        }
        for (n, turn) in shown.iter().enumerate() {
            (rows.turn, rows.id, rows.place) = (n, turn.id.clone(), 0);
            if let Some((text, images)) = &turn.prompt {
                rows.prompt(text, images);
            }
            if live && n + 1 == shown.len() {
                rows.live(turn, window);
            } else {
                rows.settled(turn, turn.last_id.as_ref().and_then(|id| replied.get(id)), window);
            }
        }
        // Held until the running turn reaches a boundary; dimmed, the desktop's way.
        for (n, Queued { id, text, files }) in queued.iter().enumerate() {
            (rows.turn, rows.id, rows.place) = (shown.len() + n, id.clone().into(), 0);
            let text = match files {
                _ if !text.is_empty() => text.clone(),
                0 => continue,
                1 => "1 attachment".into(),
                n => format!("{n} attachments").into(),
            };
            rows.push(0., &text, Kind::Prompt { text: text.clone(), queued: true });
        }
        self.turns = shown.iter().map(|t| t.id.clone()).collect();
        let paging = stamp.paging;
        self.built = Some(stamp);
        self.held_at = self.anchor();
        self.rows = rows.list;
        let kept: std::collections::HashSet<u64> = self.rows.iter().map(|r| r.key).collect();
        self.heights.retain(|key, _| kept.contains(key));
        self.measure(island, window, cx);
        // Fitting, there is no top to scroll to, so earlier turns are a line to click.
        self.earlier = !paging && !shown.is_empty() && (self.older || self.count < self.held) && self.tops().last().is_some_and(|t| *t <= CAP);
        if self.earlier {
            self.rows[0].gap = TURN;
            self.rows.insert(0, Row { gap: 0., key: hash("earlier"), turn: 0, kind: Kind::Earlier });
            self.measure(island, window, cx);
        }
    }

    /// Lays each new row out alone, once, to learn its height.
    fn measure(&mut self, island: &Entity<Island>, window: &mut Window, cx: &mut Context<Panel>) {
        let hand = Hand { island, panel: cx.weak_entity(), session: "", measuring: true, phase: None };
        let mut fresh = Vec::new();
        for row in &self.rows {
            if !self.heights.contains_key(&row.key) && self.known(&row.kind).is_none() {
                let mut el = self.row(row, &hand, window, cx);
                let room = size(AvailableSpace::Definite(px(INNER)), AvailableSpace::MinContent);
                fresh.push((row.key, el.layout_as_root(room, window, cx).height.as_f32()));
            }
        }
        self.heights.extend(fresh);
    }

    /// The height of a row that needs no measuring.
    fn known(&self, kind: &Kind) -> Option<f32> {
        match kind {
            Kind::Thumbs { .. } => Some(THUMB as f32),
            Kind::Rule => Some(5.),
            Kind::Code(code) => Some(code.lines.len() as f32 * CODE.1 + 16.),
            Kind::Image(url) => Some(self.fitted(url).1),
            _ => None,
        }
    }

    /// A message's picture at its size on the panel; the whole box until it is read.
    fn fitted(&self, url: &SharedString) -> (f32, f32) {
        let (w, h) = (PICTURE.0 as f32, PICTURE.1 as f32);
        match self.pictures.get(&(url.clone(), Size::Fit(PICTURE.0, PICTURE.1))) {
            Some(Picture::Ready(image)) => pictures::fit(image.size(0).width.0 as f32, image.size(0).height.0 as f32, w, h),
            _ => (w, h),
        }
    }

    /// Where each row starts, its gap included, and then where the last ends.
    fn tops(&self) -> Vec<f32> {
        let mut at = 0.;
        let mut tops = vec![0.];
        for row in &self.rows {
            at += row.gap + self.known(&row.kind).or_else(|| self.heights.get(&row.key).copied()).unwrap_or(0.);
            tops.push(at);
        }
        tops
    }

    /// What must not move when the rows change: the end while the reader is at
    /// it, or the row they are reading.
    fn anchor(&self) -> Hold {
        if self.rows.is_empty() || self.drawn_at >= self.furthest - 1. {
            return Hold::End;
        }
        if self.drawn_at < NEAR {
            return Hold::Offset;
        }
        let tops = self.tops();
        let n = tops.iter().rposition(|t| *t <= self.drawn_at).unwrap_or(0).min(self.rows.len() - 1);
        Hold::Row(self.rows[n].key, self.drawn_at - tops[n])
    }

    /// Settles where the transcript is scrolled to for this frame, and asks for
    /// more turns once the reader reaches the top.
    fn place(&mut self, island: &Entity<Island>, tops: &[f32], furthest: f32, window: &mut Window, cx: &mut Context<Panel>) {
        let mut at = -self.scroll.offset().y.as_f32();
        let moved = (at - self.drawn_at).abs() > 0.5;
        let was_end = !moved && self.drawn_at >= self.furthest - 1.;
        match std::mem::replace(&mut self.held_at, Hold::Offset) {
            Hold::End => at = furthest,
            Hold::Row(key, into) => {
                if let Some(n) = self.rows.iter().position(|r| r.key == key) {
                    at = tops[n] + into;
                }
            }
            // A picture read since changed the height under it.
            Hold::Offset if was_end => at = furthest,
            Hold::Offset => {}
        }
        if let Some(turn) = self.keep.take().and_then(|id| self.turns.iter().position(|t| *t == id)) {
            let own = |r: &Row| r.turn == turn && !matches!(r.kind, Kind::Loading | Kind::Earlier);
            if let (Some(first), Some(last)) = (self.rows.iter().position(own), self.rows.iter().rposition(own)) {
                // Scrolled there, the reader stays on the turn they were reading; from a
                // list that fitted, the turns asked for come into view above it.
                at = if self.furthest > 0. { tops[first] + self.rows[first].gap } else { tops[last + 1] - CAP };
            }
        }
        if moved {
            self.jump = None;
        }
        if let Some((since, from)) = self.jump {
            let t = (since.elapsed().as_secs_f32() / 0.3).min(1.);
            at = from + (furthest - from) * (1. - (1. - t).powi(3));
            if t < 1. {
                window.request_animation_frame();
            } else {
                self.jump = None;
            }
        }
        at = at.clamp(0., furthest);
        self.scroll.set_offset(point(px(0.), px(-at)));
        let top = furthest > 0. && at < NEAR;
        // Reaching the top, once per scroll; with less than that to scroll, each time.
        if top && moved && !self.earlier && (!self.near_top || furthest < NEAR) {
            self.more(island, cx);
        }
        (self.near_top, self.drawn_at, self.furthest) = (top, at, furthest);
    }

    /// Three more turns: from what is held, then from the server's older pages.
    pub fn more(&mut self, island: &Entity<Island>, cx: &mut Context<Panel>) {
        let top = self.turns.first().cloned();
        if self.count < self.held {
            self.keep = top;
            self.count += PAGE;
            return cx.notify();
        }
        if !self.older {
            return;
        }
        let (session, panel) = (self.session.clone(), cx.weak_entity());
        later(island, cx, move |i, cx| {
            crate::load_older(i, session.clone(), cx, move |cx| {
                let _ = panel.update(cx, |panel, cx| {
                    let h = &mut panel.history;
                    if h.session == session {
                        h.keep = top;
                        h.count += PAGE;
                        cx.notify();
                    }
                });
            })
        });
    }

    /// The button back to the newest turn, once the reader is far enough above it.
    fn way_down(&mut self, left: f32, window: &mut Window, cx: &mut Context<Panel>) -> Option<AnyElement> {
        let want = left > 60.;
        if self.away.is_some_and(|(was, _)| was) != want {
            self.away = Some((want, Instant::now()));
        }
        let (_, since) = self.away?;
        let t = (since.elapsed().as_secs_f32() / 0.15).min(1.);
        if t < 1. {
            window.request_animation_frame();
        } else if !want {
            self.away = None;
            return None;
        }
        let eased = 1. - (1. - t) * (1. - t);
        let shown = if want { eased } else { 1. - eased };
        let side = 24. * (0.6 + 0.4 * shown);
        let panel = cx.weak_entity();
        Some(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(24.))
                .flex()
                .justify_center()
                .items_center()
                .child(
                    div()
                        .id("way-down")
                        .occlude()
                        .size(px(side))
                        .rounded_full()
                        .bg(gpui::hsla(0., 0., 0.2, 1.))
                        .opacity(shown)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::Icon::Down, 13., white(0.8), cx))
                        .tooltip(|_, cx| tip("Scroll to bottom", cx))
                        .on_click(move |_, _, cx| {
                            let _ = panel.update(cx, |p, cx| {
                                p.history.jump = Some((Instant::now(), p.history.drawn_at));
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
        )
    }

    /// Where the light is on a live line, or `None` where the desktop holds
    /// still. One timer at a time asks for the next frame, and only while such
    /// a line is drawn.
    fn sweep(&mut self, cx: &mut Context<Panel>) -> Option<f32> {
        match self.still {
            None => {
                let still = cx.background_executor().spawn(async { crate::fluid::still() });
                self.still = Some(true);
                cx.spawn(async move |panel, cx| {
                    let still = still.await;
                    let _ = panel.update(cx, |p, cx| {
                        p.history.still = Some(still);
                        cx.notify();
                    });
                })
                .detach();
                return None;
            }
            Some(true) => return None,
            Some(false) => {}
        }
        if !std::mem::replace(&mut self.ticking, true) {
            cx.spawn(async move |panel, cx| {
                cx.background_executor().timer(TICK).await;
                let _ = panel.update(cx, |p, cx| {
                    p.history.ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        Some((now.as_millis() % (SWEEP * 1000.) as u128) as f32 / (SWEEP * 1000.))
    }

    /// Reads a picture the first time it is wanted, with a few spaced tries to ride out a blip.
    fn want(&mut self, from: &SharedString, size: Size, window: &Window, cx: &mut Context<Panel>) {
        let key = (from.clone(), size);
        if self.pictures.contains_key(&key) {
            return;
        }
        self.pictures.insert(key.clone(), Picture::Loading);
        let scale = window.scale_factor();
        cx.spawn(async move |panel, cx| {
            for wait in [0, 2, 5, 15] {
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                let from = key.0.clone();
                let read = cx.background_executor().spawn(async move { pictures::load(&from, size, scale) }).await;
                let done = read.is_some();
                let held = panel.update(cx, |p, cx| {
                    let Some(held) = p.history.pictures.get_mut(&key) else { return false };
                    *held = read.map_or(Picture::Failed, Picture::Ready);
                    cx.notify();
                    true
                });
                if done || !held.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// A picture in a box `w` by `h`; a faint one stands in until it is read,
    /// and says so where it never could be.
    fn picture(&self, from: &SharedString, size: Size, (w, h): (f32, f32), radius: f32, cx: &App) -> AnyElement {
        let fit = if matches!(size, Size::Fill(_)) { ObjectFit::Cover } else { ObjectFit::Contain };
        match self.pictures.get(&(from.clone(), size)) {
            Some(Picture::Ready(image)) => img(image.clone()).object_fit(fit).w(px(w)).h(px(h)).rounded(px(radius)).into_any_element(),
            other => div()
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .bg(white(0.06))
                .flex()
                .items_center()
                .justify_center()
                .when(matches!(other, Some(Picture::Failed)), |d| d.child(icons::icon(icons::Icon::Photo, 16., white(0.55), cx)))
                .into_any_element(),
        }
    }

    /// A strip of small pictures, scrolling sideways where they outgrow `room`.
    fn thumbs(&self, id: u64, images: &Rc<[SharedString]>, side: u32, radius: f32, room: f32, panel: &WeakEntity<Panel>, current: Option<usize>, cx: &App) -> AnyElement {
        let strip = div().flex().gap(px(4.)).children(images.iter().enumerate().map(|(n, from)| {
            let (panel, all) = (panel.clone(), images.clone());
            div()
                .id(("thumb", n))
                .flex_none()
                .relative()
                .size(px(side as f32))
                .child(self.picture(from, Size::Fill(side), (side as f32, side as f32), radius, cx))
                .when(current.is_some_and(|c| c != n), |d| d.opacity(0.45))
                .when(current == Some(n), |d| d.child(div().absolute().inset_0().rounded(px(radius)).border(px(1.5)).border_color(white(1.))))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = panel.update(cx, |p, cx| p.view(all.clone(), n, window, cx));
                })
        }));
        let wide = images.len() as f32 * (side as f32 + 4.) - 4.;
        if wide <= room {
            return strip.into_any_element();
        }
        div().id(("strip", id)).w(px(room)).overflow_x_scroll().restrict_scroll_to_axis().child(strip).into_any_element()
    }

    fn row(&self, row: &Row, hand: &Hand, window: &Window, cx: &App) -> AnyElement {
        let base = div().w_full().text_size(px(BODY)).line_height(px(LINE)).text_color(white(0.85));
        let words = |rich: &Rc<Rich>, part: u64| -> AnyElement {
            if rich.links.is_empty() || hand.measuring {
                return rich.text().into_any_element();
            }
            let (ranges, urls): (Vec<_>, Vec<_>) = rich.links.iter().cloned().unzip();
            InteractiveText::new(("words", row.key ^ part), rich.text())
                .on_click(ranges, move |n, _, cx| {
                    if ["https://", "http://", "mailto:"].iter().any(|s| urls[n].starts_with(s)) {
                        cx.open_url(&urls[n]);
                    }
                })
                .into_any_element()
        };
        match &row.kind {
            Kind::Loading => base.flex().justify_center().child(spinner(hand.measuring)).into_any_element(),
            Kind::Earlier => {
                let (panel, island) = (hand.panel.clone(), hand.island.clone());
                base.text_size(px(ASIDE))
                    .flex()
                    .justify_center()
                    .text_color(white(0.4))
                    .child(div().id("earlier").child("Show earlier").on_click(move |_, _, cx| {
                        let _ = panel.update(cx, |p, cx| p.history.more(&island, cx));
                    }))
                    .into_any_element()
            }
            Kind::Prompt { text, queued } => base
                .pl(px(64.))
                .flex()
                .justify_end()
                .when(*queued, |d| d.opacity(0.55))
                .child(
                    div()
                        .min_w_0()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(12.))
                        .bg(white(0.1))
                        .child(div().line_clamp(2).text_ellipsis().child(text.clone())),
                )
                .into_any_element(),
            Kind::Thumbs { images, right } => base
                .flex()
                .when(*right, |d| d.justify_end())
                .child(self.thumbs(row.key, images, THUMB, 8., if *right { INNER - 64. } else { INNER }, &hand.panel, None, cx))
                .into_any_element(),
            Kind::Work(label) => {
                let (island, session) = (hand.island.clone(), hand.session.to_string());
                let line = div().id(("work", row.key)).child(label.clone());
                base.text_size(px(ASIDE))
                    .text_color(white(0.4))
                    .flex()
                    .child(line.tooltip(|_, cx| tip("Open in Dray", cx)).on_click(move |_, _, cx| {
                        let session = session.clone();
                        later(&island, cx, move |i, cx| crate::show_in_app(i, session, cx))
                    }))
                    .into_any_element()
            }
            Kind::Replied(to) => {
                let bot = hand.island.read(cx).bots.iter().find(|b| b.id == to.bot.as_ref());
                let name: SharedString = bot.map_or_else(|| to.title.clone(), |b| b.name.clone().into());
                base.text_size(px(ASIDE))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().text_color(white(0.4)).child("Replied to"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(crate::bots::face(&to.bot, bot.and_then(|b| b.avatar.as_ref()), 14., cx))
                            .child(div().text_color(white(0.7)).child(name)),
                    )
                    .into_any_element()
            }
            Kind::Prose(rich) => base.child(words(rich, 0)).into_any_element(),
            Kind::Heading(level, rich) => base
                .pt(px(2.))
                .when(*level <= 2, |d| d.text_size(px(15.)).line_height(px(20.)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(white(1.))
                .child(words(rich, 0))
                .into_any_element(),
            Kind::Quote(rich) => base
                .relative()
                .pl(px(10.))
                .text_color(white(0.55))
                .child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(white(0.2)))
                .child(words(rich, 0))
                .into_any_element(),
            Kind::Item { marker, text, indent } => base
                .pl(px(*indent as f32 * 14.))
                .flex()
                .gap(px(6.))
                .child(div().flex_none().text_color(white(0.4)).child(marker.clone()))
                .child(div().flex_1().min_w_0().child(words(text, 0)))
                .into_any_element(),
            Kind::Code(code) => code_block(row.key, code.clone(), window).into_any_element(),
            Kind::Rule => base.py(px(2.)).child(div().h(px(1.)).bg(white(0.15))).into_any_element(),
            Kind::Row(table, n) => {
                let (last, wide) = (n + 1 == table.rows.len(), table.widths.iter().sum::<f32>());
                let cells = table.widths.iter().enumerate().map(|(c, w)| {
                    let cell = table.rows[*n].get(c).map(|rich| words(rich, 1 + c as u64));
                    div().flex_none().w(px(*w)).px(px(CELL.0)).py(px(CELL.1)).min_h(px(LINE + 2. * CELL.1)).children(cell)
                });
                let line = |d: gpui::Div| d.absolute().bg(white(0.15));
                // Over the cells, as a border inside one would narrow its text.
                let columns = table.widths.iter().scan(0., |x, w| {
                    *x += w;
                    Some(*x)
                });
                let grid = div()
                    .relative()
                    .flex_none()
                    .w(px(wide))
                    .flex()
                    .font_weight(weight(*n))
                    .when(*n == 0, |d| d.bg(white(0.06)).rounded_t(px(10.)))
                    .children(cells)
                    .children(columns.take(table.widths.len().saturating_sub(1)).map(|x| line(div()).left(px(x - 0.5)).top_0().bottom_0().w(px(1.))))
                    .when(*n > 0, |d| d.child(line(div()).top(px(-0.5)).left_0().right_0().h(px(1.))))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_color(white(0.15))
                            .border_l_1()
                            .border_r_1()
                            .when(*n == 0, |d| d.border_t_1().rounded_t(px(10.)))
                            .when(last, |d| d.border_b_1().rounded_b(px(10.))),
                    );
                if wide <= INNER || hand.measuring {
                    return base.flex().child(grid).into_any_element();
                }
                base.child(div().id(("table", row.key)).flex().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&table.scroll).child(grid))
                    .into_any_element()
            }
            Kind::Image(url) => {
                let (panel, one): (_, Rc<[SharedString]>) = (hand.panel.clone(), Rc::new([url.clone()]));
                base.flex()
                    .child(
                        div()
                            .id(("image", row.key))
                            .child(self.picture(url, Size::Fit(PICTURE.0, PICTURE.1), self.fitted(url), 8., cx))
                            .on_click(move |_, window, cx| {
                                let _ = panel.update(cx, |p, cx| p.view(one.clone(), 0, window, cx));
                            }),
                    )
                    .into_any_element()
            }
            Kind::Failure(text) => failure(text, cx).into_any_element(),
            Kind::Unread(text) => {
                let (island, session) = (hand.island.clone(), hand.session.to_string());
                let retry = div().id("read-again").flex_none().font_weight(FontWeight::SEMIBOLD).text_color(white(0.7)).child("Retry");
                failure(text, cx)
                    .gap(px(8.))
                    .child(retry.on_click(move |_, _, cx| {
                        let session = session.clone();
                        later(&island, cx, move |i, cx| crate::load_transcript(i, session, cx))
                    }))
                    .into_any_element()
            }
            Kind::Working => base.child(shimmer("Working", white(0.5), hand.phase)).into_any_element(),
            Kind::Call(call) => {
                let pending = call.state == State::Pending;
                let verb = tools::label(&call.name, pending).to_string();
                let tint = if call.state == State::Failed { rgb(RED).into() } else { white(0.55) };
                base.flex()
                    .gap(px(6.))
                    .child(div().flex_none().child(shimmer(&verb, tint, hand.phase.filter(|_| pending))))
                    .children(call.summary.clone().map(|s| {
                        div().flex_1().min_w_0().font_family(MONO).text_color(white(0.35)).whitespace_nowrap().overflow_hidden().text_ellipsis_middle().child(s)
                    }))
                    .into_any_element()
            }
        }
    }
}

/// `exclamationmark.circle.fill` and the sentence beside it, three lines at most.
fn failure(text: &SharedString, cx: &App) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .gap(px(6.))
        .text_size(px(ASIDE))
        .line_height(px(16.))
        .text_color(rgb(RED))
        .child(div().flex_none().pt(px(1.5)).child(icons::icon(icons::Icon::Failed, 13., rgb(RED).into(), cx)))
        .child(div().min_w_0().line_clamp(3).text_ellipsis().child(text.clone()))
}

/// A fenced block: only the lines on screen are shaped, however long it is.
fn code_block(key: u64, code: Rc<Code>, _: &Window) -> impl IntoElement {
    let (lines, inner) = (code.lines.len() as f32, (code.width.ceil() + 16.).max(INNER));
    let height = lines * CODE.1 + 16.;
    let scroll = code.scroll.clone();
    let text = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let mask = window.content_mask().bounds;
            let first = ((mask.top() - bounds.top()).as_f32() - 8.).max(0.) / CODE.1;
            let last = ((mask.bottom() - bounds.top()).as_f32() - 8.).max(0.) / CODE.1;
            for n in first as usize..(last.ceil() as usize).min(code.lines.len()) {
                let at = bounds.origin + point(px(8.), px(8. + n as f32 * CODE.1));
                let line = shape(code.lines[n].clone(), window);
                let _ = line.paint(at, px(CODE.1), gpui::TextAlign::Left, None, window, cx);
            }
        },
    )
    .flex_none()
    .w(px(inner))
    .h(px(height));
    let shell = div().id(("code", key)).w_full().h(px(height)).rounded(px(8.)).bg(white(0.06)).flex();
    if inner <= INNER { shell.overflow_hidden().child(text) } else { shell.overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&scroll).child(text) }
}

/// The desktop's `shimmer-text`: a highlight sweeping across, each letter lit
/// by where the light is. Holds still with no `phase`.
fn shimmer(text: &str, tint: Hsla, phase: Option<f32>) -> StyledText {
    let letters = text.chars().count().max(1) as f32;
    let styled = StyledText::new(text.to_string());
    let Some(phase) = phase else { return styled.with_highlights([(0..text.len(), HighlightStyle { color: Some(tint), ..Default::default() })]) };
    styled.with_highlights(text.char_indices().enumerate().map(|(n, (at, c))| {
        let lit = light((n as f32 + 0.5) / letters, phase);
        (at..at + c.len_utf8(), HighlightStyle { color: Some(tint.opacity(lit)), ..Default::default() })
    }))
}

/// How lit a point `x` along the line is: half, but for a band round the light.
fn light(x: f32, phase: f32) -> f32 {
    let along = x - (phase * 2. - 1.);
    1. - 0.5 * ((along - 0.5).abs() / 0.15).min(1.)
}

/// The small spinner over an older page being read: spokes, one step at a time.
fn spinner(still: bool) -> AnyElement {
    let draw = |step: usize| {
        canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let middle = b.center();
                for n in 0..8 {
                    let turn = n as f32 / 8. * std::f32::consts::TAU;
                    let (x, y) = (turn.sin(), -turn.cos());
                    let mut path = gpui::PathBuilder::stroke(px(1.75));
                    path.move_to(middle + point(px(x * 3.5), px(y * 3.5)));
                    path.line_to(middle + point(px(x * 7.), px(y * 7.)));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, white(0.15 + 0.5 * ((n + 8 - step) % 8) as f32 / 7.));
                    }
                }
            },
        )
        .size(px(16.))
    };
    if still {
        return draw(0).into_any_element();
    }
    use gpui::AnimationExt;
    div()
        .size(px(16.))
        .with_animation("paging", gpui::Animation::new(Duration::from_millis(800)).repeat(), move |d, t| d.child(draw((t * 8.) as usize % 8)))
        .into_any_element()
}

/// A tooltip, the words the Mac's `help` says.
struct Tip(&'static str);

fn tip(words: &'static str, cx: &mut App) -> gpui::AnyView {
    cx.new(|_| Tip(words)).into()
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(rgb(0x2a2a2a))
            .border_1()
            .border_color(white(0.15))
            .text_size(px(crate::panel::SMALL))
            .text_color(white(0.85))
            .child(self.0)
    }
}

impl Viewing {
    fn go(&mut self, index: usize) {
        self.from = self.at().0;
        self.since = Instant::now();
        self.index = index;
    }

    /// A sideways swipe steps once, the way the fingers went: left for the next.
    fn swipe(&mut self, x: f32, y: f32) -> Option<isize> {
        // Neither end of a swipe is said on X11, so a pause ends one.
        if self.moved.elapsed() > Duration::from_millis(150) {
            (self.swiped, self.stepped) = (0., false);
        }
        self.moved = Instant::now();
        if self.stepped || x.abs() <= y.abs() {
            return None;
        }
        self.swiped += x;
        (self.swiped.abs() > 30.).then(|| {
            self.stepped = true;
            if self.swiped < 0. { 1 } else { -1 }
        })
    }
}

impl History {
    pub fn view(&mut self, images: Rc<[SharedString]>, index: usize) {
        let now = Instant::now();
        // From the strip under the pictures, a step; from the transcript, its opening.
        match &mut self.viewing {
            Some(v) => v.go(index),
            None => {
                self.viewing =
                    Some(Viewing { images, index, from: index as f32, since: now, opened: now, swiped: 0., stepped: false, moved: now });
            }
        }
    }

    /// One picture over the card, its neighbours peeking in at the sides and
    /// the whole set under it: a click on a neighbour goes there, any other
    /// click closes.
    pub fn viewer(&mut self, window: &mut Window, cx: &mut Context<Panel>) -> Option<AnyElement> {
        let v = self.viewing.as_ref()?;
        let (images, index, (at, sliding)) = (v.images.clone(), v.index, v.at());
        let shown = (v.opened.elapsed().as_secs_f32() / 0.15).min(1.);
        if sliding || shown < 1. {
            window.request_animation_frame();
        }
        let many = images.len() > 1;
        for (n, from) in images.iter().enumerate() {
            if n.abs_diff(index) <= 1 {
                self.want(from, LARGE, window, cx);
            }
            if many {
                self.want(from, Size::Fill(STRIP), window, cx);
            }
        }
        let room = INNER + 24. - 12.;
        let width = if many { room * 0.8 } else { room - 16. };
        let panel = cx.weak_entity();
        let close = {
            let panel = panel.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = panel.update(cx, |p, cx| p.stop_viewing(window, cx));
            }
        };
        let near = (0..images.len()).filter(|n| (*n as f32 - at).abs() < 2.);
        let row = div().flex_1().min_h_0().w_full().relative().overflow_hidden().children(near.map(|n| {
            let (close, panel) = (close.clone(), panel.clone());
            let picture = match self.pictures.get(&(images[n].clone(), LARGE)) {
                Some(Picture::Ready(image)) => img(image.clone()).object_fit(ObjectFit::Contain).size_full().rounded(px(8.)).into_any_element(),
                other => div()
                    .size_full()
                    .rounded(px(8.))
                    .bg(white(0.06))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(matches!(other, Some(Picture::Failed)), |d| d.child(icons::icon(icons::Icon::Photo, 16., white(0.55), cx)))
                    .into_any_element(),
            };
            div()
                .id(("picture", n))
                .absolute()
                .top_0()
                .bottom_0()
                .left(px((room - width) / 2. + (n as f32 - at) * (width + BESIDE)))
                .w(px(width))
                .when(n != index, |d| d.opacity(0.4))
                .child(picture)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if n == index {
                        close(window, cx);
                    } else {
                        let _ = panel.update(cx, |p, cx| {
                            if let Some(v) = &mut p.history.viewing {
                                v.go(n);
                            }
                            cx.notify();
                        });
                    }
                })
        }));
        let strip = many.then(|| div().px(px(8.)).flex().justify_center().child(self.thumbs(1, &images, STRIP, 6., room - 16., &panel, Some(index), cx)));
        Some(
            div()
                .id("viewer")
                .occlude()
                .absolute()
                .inset(px(6.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(14.))
                .bg(rgb(0x000000))
                .opacity(1. - (1. - shown) * (1. - shown))
                .child(row)
                .children(strip)
                .on_click(move |_, window, cx| close(window, cx))
                .on_scroll(cx.listener(|p, e: &gpui::ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    let by = e.delta.pixel_delta(px(LINE));
                    let step = p.history.viewing.as_mut().and_then(|v| v.swipe(by.x.as_f32(), by.y.as_f32()));
                    if let Some(step) = step {
                        p.history.step(step);
                        cx.notify();
                    }
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_wraps_its_widest_columns_first() {
        assert_eq!(columns_in(&[100., 100.], 494.), [100., 100.]);
        assert_eq!(columns_in(&[60., 900., 300.], 494.), [60., 217., 217.]);
        // Too many to fit: each keeps its floor, and the table scrolls.
        assert_eq!(columns_in(&[400.; 10], 494.), [72.; 10]);
        assert_eq!(columns_in(&[], 494.), Vec::<f32>::new());
    }

    #[test]
    fn the_light_sweeps_across_and_off() {
        assert_eq!(light(0.5, 0.5), 1.);
        assert_eq!(light(0., 0.5), 0.5);
        assert_eq!((light(0.5, 0.), light(0.5, 0.999)), (0.5, 0.5));
    }

    #[test]
    fn a_swipe_steps_once_the_way_the_fingers_went() {
        let now = Instant::now();
        let images: Rc<[SharedString]> = Rc::new(["a".into(), "b".into()]);
        let mut v = Viewing { images, index: 0, from: 0., since: now, opened: now, swiped: 0., stepped: false, moved: now };
        assert_eq!(v.swipe(-20., 1.), None);
        assert_eq!(v.swipe(-20., 1.), Some(1));
        assert_eq!(v.swipe(-90., 1.), None);
        v.moved = now - Duration::from_secs(1);
        assert_eq!(v.swipe(5., 40.), None);
        assert_eq!(v.swipe(40., 2.), Some(-1));
    }
}
