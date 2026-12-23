//! What the island draws: the panel — a waiting card, or the pinned session
//! while none waits — and the pill that says cards are waiting.

use crate::asks::{AskKind, Permission, Question, ToolLine};
use crate::draft::{Field, Menu, Target};
use crate::newtask::{self, STANCES};
use crate::orb::Dictation;
use crate::prefs::{self, Mode, Placement};
use crate::{Island, Link, Step};
use crate::{ROOM, WIDTH};
use crate::fluid;
use crate::history::History;
use crate::icons::{self, Icon};
use gpui::AnimationExt;
use gpui::{
    AnyElement, App, BoxShadow, Context, Entity, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, PathBuilder, Pixels, SharedString, Window, canvas, deferred, div, point, prelude::*, px, rgb,
};

/// A command's font: fontconfig resolves the generic name, DirectWrite wants a real one.
pub const MONO: &str = if cfg!(windows) { "Consolas" } else { "monospace" };

const YELLOW: u32 = 0xffd23f;
/// The Mac's waiting dot, `StatusDot.waiting`.
const WAITING: u32 = 0xe5c057;
/// The Mac's `StatusDot.unread`: a finished session not yet seen.
const UNREAD: u32 = 0x09bb83;
pub const RED: u32 = 0xff6b5e;
/// The card's fill on a denial's flash, as the Mac turns its card red.
const DENIED: u32 = 0xc4392f;
/// The most a card's question or the waiting list may take before it
/// scrolls, as the Mac caps them; less on a short screen.
const BODY_CAP: f32 = 420.;
/// Room under (or over) the card for a dropdown, which hangs past it.
const MENU_ROOM: f32 = 250.;
/// What the right-click menu needs of the window, which a short draft is less than.
const MENU_TALL: f32 = 200.;
/// The model menu: wide enough for every agent's name on its track.
const MODEL_MENU: f32 = 300.;
/// The draft's rows: three tall at most, then they scroll.
const ROWS_CAP: f32 = 3. * 32. + 2. * 10.;
/// A file tile in a strip: a thumbnail up to twice 56pt wide, and its ✕.
const TILE: f32 = 132.;
/// What the card's border and padding leave of its width.
pub const INNER: f32 = WIDTH - 2. - 24.;
/// The type: 13pt body, 12 for asides, 11 for the smallest.
pub const BODY: f32 = 13.;
pub const ASIDE: f32 = 12.;
pub const SMALL: f32 = 11.;

pub fn white(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 1., alpha)
}

/// Runs `f` once the current update is over: closing or reopening a window
/// from inside its own listener would pull it out from under GPUI.
pub fn later(island: &Entity<Island>, cx: &mut App, f: impl FnOnce(&Entity<Island>, &mut App) + 'static) {
    let island = island.clone();
    cx.defer(move |cx| f(&island, cx));
}

pub struct Panel {
    island: Entity<Island>,
    focus: FocusHandle,
    /// What the panel drew last: a card, or the draft. The keyboard follows a
    /// change between them, as the Mac's focus does.
    showing_card: Option<bool>,
    /// The picked session's last turns, as this visit has scrolled them.
    pub history: History,
}

impl Panel {
    pub fn new(island: Entity<Island>, focus: FocusHandle) -> Self {
        Self { island, focus, showing_card: None, history: History::default() }
    }

    /// Puts one of the transcript's pictures over the card, the keyboard with it.
    pub fn view(&mut self, images: std::rc::Rc<[SharedString]>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.history.view(images, index);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn stop_viewing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history.stop_viewing();
        let typing = self.island.read(cx).draft().typing.read(cx).focus().clone();
        window.focus(&typing, cx);
        cx.notify();
    }

    /// Whether the open question's text box holds the keyboard, when digits
    /// and Enter are the box's and not the card's.
    fn typing(&self, window: &Window, cx: &App) -> bool {
        let card = &self.island.read(cx).card;
        card.inputs.get(card.index).is_some_and(|i| i.focus_handle(cx).is_focused(window))
    }

    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // No key reaches the draft under a picture, or ⏎ would send what the reader cannot see.
        if self.history.viewing() {
            match e.keystroke.key.as_str() {
                "escape" => self.stop_viewing(window, cx),
                "left" => self.history.step(-1),
                "right" => self.history.step(1),
                _ => {}
            }
            cx.stop_propagation();
            return cx.notify();
        }
        let island = self.island.clone();
        let current = island.read(cx).card_up(cx);
        if current.is_none() {
            return self.draft_key(e, window, cx);
        }
        let key = e.keystroke.key.as_str();
        let typing = self.typing(window, cx);
        match key {
            "escape" => later(&island, cx, |i, cx| crate::close(i, cx)),
            "enter" => {
                if let Some((_, ask)) = &current
                    && matches!(ask.kind, AskKind::Questions(_))
                {
                    advance(&island, window, &self.focus, cx);
                }
            }
            _ if !typing && !e.keystroke.modifiers.modified() => {
                let Some(n) = key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) else { return };
                let Some((_, ask)) = current else { return };
                match &ask.kind {
                    AskKind::Permission(p) => {
                        if let Some(option) = p.options.get(n - 1) {
                            let id = option.id.clone();
                            later(&island, cx, move |i, cx| crate::respond(i, id, cx));
                        }
                    }
                    AskKind::Questions(qs) => {
                        let index = island.read(cx).card.index;
                        if let Some(option) = qs.get(index).and_then(|q| q.options.get(n - 1)) {
                            toggle_pick(&island, index, option.label.clone(), qs[index].multi_select, cx);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The draft's keys: ⏎ sends, Ctrl+⏎ queues the box as a row, ↑/↓ walk
    /// the switcher while the box is empty or the switcher is open, Ctrl+N is
    /// a new task, Ctrl+F the switcher's search, Ctrl+S saves a Dray draft, Esc
    /// steps back out. On a new task Shift+Tab and Ctrl+Shift+A, E, T and P step
    /// the bar's picks.
    fn draft_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let island = self.island.clone();
        let m = &e.keystroke.modifiers;
        let (list, menu, empty) = {
            let d = island.read(cx).draft();
            (d.list_shown, d.menu.is_some(), d.typing.read(cx).text().is_empty())
        };
        let listening = island.read(cx).draft().listening();
        if m.shift && !m.alt && !m.platform && island.read(cx).draft().target == Some(Target::New) {
            let step = match (e.keystroke.key.as_str(), m.control) {
                ("a", true) => Some(Step::Agent),
                ("tab", false) => Some(Step::Model),
                ("e", true) => Some(Step::Effort),
                ("t", true) => Some(Step::Worktree),
                ("p", true) => Some(Step::Project),
                _ => None,
            };
            if let Some(step) = step {
                // Or the box types the tab too.
                cx.stop_propagation();
                return later(&island, cx, move |i, cx| crate::step_pick(i, step, cx));
            }
        }
        match (e.keystroke.key.as_str(), m.control, m.shift || m.alt || m.platform) {
            ("escape", true, false) => later(&island, cx, |i, cx| crate::cancel_dictation(i, cx)),
            // Mid-sentence Esc does nothing, so a recording never ends by accident.
            ("escape", false, false) if listening => {}
            ("escape", false, false) => {
                if menu || list {
                    island.update(cx, |island, cx| {
                        let d = island.draft_mut();
                        if menu {
                            d.menu = None;
                        } else {
                            d.list_shown = false;
                            d.want_focus = Some(Field::Typing);
                        }
                        cx.notify();
                    });
                } else {
                    later(&island, cx, |i, cx| crate::close(i, cx));
                }
            }
            ("enter", false, false) if list => later(&island, cx, |i, cx| crate::choose(i, None, cx)),
            ("enter", false, false) => later(&island, cx, |i, cx| crate::send(i, cx)),
            ("enter", true, false) => later(&island, cx, |i, cx| crate::add_typed(i, cx)),
            ("up" | "down", false, false) if !menu && (list || empty) => {
                let delta = if e.keystroke.key == "up" { -1 } else { 1 };
                later(&island, cx, move |i, cx| crate::move_list(i, delta, cx));
            }
            ("s", true, false) => later(&island, cx, crate::save_draft),
            ("n", true, false) => later(&island, cx, |i, cx| crate::pick_target(i, Target::New, cx)),
            ("f", true, false) => {
                island.update(cx, |island, cx| {
                    let d = island.draft_mut();
                    d.list_shown = true;
                    d.want_focus = Some(Field::Search);
                    cx.notify();
                });
            }
            _ => {}
        }
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.island.clone();
        let card_up = self.island.read(cx).card_up(cx);
        // The keyboard follows the panel: into the box for a draft, onto the
        // panel for a card, and wherever a key asked for it.
        let mut want = self.island.read(cx).draft().want_focus;
        if self.showing_card != Some(card_up.is_some()) && self.island.read(cx).flash.is_none() {
            // A focus asked for outranks the default, and listening keeps the
            // keys on the panel, since the box is hidden or gone.
            let listening = self.island.read(cx).draft().listening();
            if self.showing_card.is_some() && want.is_none() {
                want = Some(if card_up.is_some() || listening { Field::Panel } else { Field::Typing });
            }
            self.showing_card = Some(card_up.is_some());
        }
        if let Some(field) = want {
            let handle = {
                let d = self.island.read(cx).draft();
                match field {
                    Field::Typing => d.typing.read(cx).focus().clone(),
                    Field::Search => d.search.read(cx).focus().clone(),
                    Field::Panel => self.focus.clone(),
                }
            };
            window.focus(&handle, cx);
            self.island.update(cx, |island, _| island.draft_mut().want_focus = None);
        }
        let history = self.history.draw(&state, window, cx);
        if self.island.read(cx).draft().listening() {
            self.history.stop_viewing();
        }
        let viewer = self.history.viewer(window, cx);
        let island = self.island.read(cx);
        let draft_up = island.flash.is_none() && card_up.is_none();
        let content: AnyElement = if let Some(label) = island.flash {
            flash(label).into_any_element()
        } else if let Some((key, _)) = &card_up {
            card(&state, island, key, &self.focus, cx).into_any_element()
        } else {
            draft_view(&state, island, history, cx).into_any_element()
        };
        let menu = island.menu.then(|| placement_menu(&state, island));
        let glass = island.glass;
        let top = island.placement == Placement::Top;
        let fill = if island.flash == Some("Denied") { rgb(DENIED) } else { rgb(0x000000) };
        let waiting = island.asks.attention().len();
        let peeks = (island.flash.is_none() && !island.listed && card_up.is_some() && waiting > 1)
            .then(|| peeks(waiting - 1));
        let switcher = (draft_up && island.draft().list_shown && matches!(island.link, Link::Up))
            .then(|| switcher(&state, island, glass, cx).into_any_element());
        // Room in the window for a bar dropdown, which hangs past the card.
        let dropdown_room = (draft_up && island.draft().menu.is_some()).then(|| div().h(px(MENU_ROOM)).into_any_element());
        // A held key's visit, or a reply read aloud, draws as recording does: the face alone.
        let recording = draft_up && (island.draft().listening() || island.avatar_only(cx));
        // Expanded records as the orb alone, over whatever is beneath; compact
        // shrinks the card to its orb and clock.
        let bare = recording && island.mode == Mode::Expanded && glass;
        let fits = recording && island.mode == Mode::Compact;
        let body = div()
            .when(!fits, |d| d.w_full())
            .when(!bare, |d| {
                d.bg(fill)
                    .border_color(white(0.12))
                    .map(|d| match (glass, top) {
                        // The notch shape: flush with the bar above, its bottom rounded,
                        // and no line along the top edge, which would read as a border on the bar.
                        (true, true) => d.rounded_b(px(20.)).border_l_1().border_r_1().border_b_1(),
                        (true, false) => d.rounded(px(20.)).border_1(),
                        (false, _) => d.border_1(),
                    })
                    .when(glass, |d| d.shadow(vec![shadow(gpui::hsla(0., 0., 0., 0.35), 5., 2.)]))
            })
            .relative()
            .child(content)
            .children(viewer);
        // The switcher is a card of its own on the far side from the edge the
        // panel hangs from, as on the Mac.
        let frame = div()
            .flex_none()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .when(glass, |d| d.px(px(ROOM)).pb(px(ROOM)).when(!top, |d| d.pt(px(ROOM))))
            .when(island.menu, |d| d.min_h(px(MENU_TALL)).when(!top, |d| d.justify_end()))
            .map(|d| {
                let card = div().w_full().flex().flex_col().items_center().child(body).children(peeks);
                if top {
                    d.child(card).children(switcher).children(dropdown_room)
                } else {
                    d.children(dropdown_room).children(switcher).child(card)
                }
            })
            .when(glass && top && !bare && !fits, |d| d.child(ear(true, fill.into())).child(ear(false, fill.into())));
        let fit = state.clone();
        div()
            // The window follows what it draws: its first child is the frame.
            .on_children_prepainted(move |bounds, window, cx| {
                let Some(frame) = bounds.first() else { return };
                let wanted = frame.size.height.as_f32().ceil();
                if (wanted - window.bounds().size.height.as_f32()).abs() > 1. {
                    let width = window.bounds().size.width.as_f32();
                    later(&fit, cx, move |i, cx| crate::fit(i, false, width, wanted, cx));
                }
            })
            .id("panel")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .when(!glass, |d| d.bg(rgb(0x000000)))
            .text_size(px(BODY))
            .text_color(white(0.92))
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                later(&this.island, cx, move |i, cx| crate::drop_files(i, &paths, cx));
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.island.update(cx, |island, cx| {
                        island.menu = !island.menu;
                        cx.notify();
                    });
                }),
            )
            .child(frame)
            .children(menu)
    }
}

/// GPUI's blur reaches about twice its radius, where SwiftUI's stops near it,
/// so the Mac's radius 12 is about 5 here — enough to stay inside `ROOM`, past
/// which the window edge cuts the shadow off square.
fn shadow(color: Hsla, blur: f32, y: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}

/// One of the notch shape's top corners, flaring out into the bar the way
/// the Mac's notch meets the screen edge: `NotchShape`'s quarter curve, in
/// the room beside the card.
fn ear(left: bool, fill: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (x, y, e) = (b.origin.x, b.origin.y, b.size.width);
            let at = |dx: Pixels, dy: Pixels| point(x + dx, y + dy);
            let mut path = PathBuilder::fill();
            if left {
                path.move_to(at(px(0.), px(0.)));
                path.curve_to(at(e, e), at(e, px(0.)));
                path.line_to(at(e, px(0.)));
            } else {
                path.move_to(at(e, px(0.)));
                path.curve_to(at(px(0.), e), at(px(0.), px(0.)));
                path.line_to(at(px(0.), px(0.)));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, fill);
            }
        },
    )
    .absolute()
    .top_0()
    .when(left, |d| d.left_0())
    .when(!left, |d| d.right_0())
    .size(px(ROOM))
}

/// The edges of the cards waiting under the one shown, two at most, so the
/// stack reads at a glance: the Mac's `AskPeeks`.
fn peeks(count: usize) -> impl IntoElement {
    div().flex().flex_col().items_center().children((0..count.min(2)).map(|i| {
        div()
            .w(px(WIDTH - (i as f32 + 1.) * 28.))
            .h(px(7.))
            .rounded_b(px(10.))
            .bg(gpui::hsla(0., 0., if i == 0 { 0.1 } else { 0.06 }, 1.))
            .border_l_1()
            .border_r_1()
            .border_b_1()
            .border_color(white(0.1))
    }))
}

/// What a card's body may take: the Mac's cap, less on a screen too short
/// for it once the header, padding and room are counted.
fn cap(cx: &App) -> f32 {
    BODY_CAP.min(crate::work_height(cx) - 120.).max(120.)
}

fn shell() -> gpui::Div {
    div().flex_none().w_full().flex().flex_col().gap(px(10.)).p(px(12.))
}

/// The last answer's word while the panel closes on it.
fn flash(label: &'static str) -> impl IntoElement {
    let mark = if label == "Denied" { "✕" } else { "✓" };
    shell().px(px(16.)).child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!("{mark}  {label}")))
}

/// A waiting card: the header naming the session, then its question, or the
/// list of every waiting session when the title was clicked.
fn card(state: &Entity<Island>, island: &Island, key: &str, focus: &FocusHandle, cx: &App) -> impl IntoElement {
    let keys = island.asks.attention();
    let listed = island.listed && keys.len() > 1;
    let mut el = shell();
    if listed {
        el = el.child(waiting_list(state, island, &keys, key).id("waiting-scroll").max_h(px(cap(cx))).overflow_y_scroll());
    } else {
        el = el.child(header(state, island, &keys, key));
        if let Some((_, ask)) = island.current() {
            // A long option list scrolls rather than pushing the buttons off screen.
            el = el.child(
                div().id(("ask-scroll", island.card.index)).max_h(px(cap(cx))).overflow_y_scroll().child(match &ask.kind {
                    AskKind::Permission(p) => permission(state, island, p).into_any_element(),
                    AskKind::Questions(qs) => questions(state, island, qs, focus, cx).into_any_element(),
                }),
            );
        }
    }
    el.children(island.notice.clone().map(|n| div().text_size(px(ASIDE)).text_color(rgb(RED)).child(n)))
}

/// Ctrl-click on a title opens the session in Dray, as ⌘-click does on the Mac.
fn title_click(
    state: Entity<Island>,
    key: String,
    otherwise: impl Fn(&Entity<Island>, &mut App) + 'static,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |e, _, cx| {
        if e.modifiers.control {
            let key = key.clone();
            later(&state, cx, move |i, cx| crate::show_in_app(i, key, cx));
        } else {
            otherwise(&state, cx);
        }
    }
}

fn header(state: &Entity<Island>, island: &Island, keys: &[String], key: &str) -> impl IntoElement {
    let more = keys.len().saturating_sub(1);
    let title = div()
        .id("title")
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(white(if more > 0 { 0.6 } else { 0.45 }))
        .when(more > 0, |d| d.hover(|s| s.text_color(white(0.9))))
        .child(div().truncate().child(island.title(key)))
        .children((more > 0).then(|| {
            div()
                .flex_none()
                .px(px(6.))
                .h(px(18.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(white(0.18))
                .text_size(px(SMALL))
                .child(format!("+{more}"))
        }))
        .on_mouse_down(
            MouseButton::Left,
            title_click(state.clone(), key.to_string(), move |i, cx| {
                if more > 0 {
                    i.update(cx, |island, cx| {
                        island.listed = !island.listed;
                        cx.notify();
                    });
                }
            }),
        );
    let dismiss = |id: &'static str, label: &'static str, session: Option<String>| {
        let state = state.clone();
        div()
            .id(id)
            .text_size(px(ASIDE))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(white(0.5))
            .hover(|s| s.text_color(white(0.9)))
            .child(label)
            .on_click(move |_, _, cx| {
                let session = session.clone();
                later(&state, cx, move |i, cx| crate::dismiss(i, session, cx));
            })
    };
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(div().flex_1().min_w_0().child(title))
        .child(dismiss("dismiss", "Dismiss", Some(key.to_string())))
        .children((more > 0).then(|| dismiss("dismiss-all", "Dismiss all", None)))
        .child(div().text_size(px(ASIDE)).text_color(white(0.3)).child("Esc"))
}

/// Every waiting session by title; a click opens its card.
fn waiting_list(state: &Entity<Island>, island: &Island, keys: &[String], current: &str) -> gpui::Div {
    div().flex().flex_col().gap(px(2.)).children(keys.iter().enumerate().map(|(n, k)| {
        let on = k == current;
        let pick_key = k.clone();
        div()
            .id(("waiting", n))
            .px(px(10.))
            .h(px(30.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .when(on, |d| d.bg(white(0.08)).font_weight(gpui::FontWeight::SEMIBOLD))
            .text_color(white(if on { 0.95 } else { 0.75 }))
            .hover(|s| s.bg(white(0.08)))
            .child(div().truncate().child(island.title(k)))
            .on_mouse_down(
                MouseButton::Left,
                title_click(state.clone(), k.clone(), move |i, cx| {
                    let k = pick_key.clone();
                    later(i, cx, move |i, cx| crate::pick(i, k, cx));
                }),
            )
    }))
}

/// A pickable row: lifted under the pointer, brighter once picked.
fn item(id: (&'static str, usize), on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .px(px(10.))
        .min_h(px(30.))
        .rounded(px(8.))
        .bg(white(if on { 0.2 } else { 0.08 }))
        .hover(move |s| s.bg(white(if on { 0.2 } else { 0.13 })))
}

fn number(n: usize) -> impl IntoElement {
    div().w(px(10.)).text_color(white(0.3)).child(if n < 9 { (n + 1).to_string() } else { String::new() })
}

/// A permission as one line, its command behind a click, then its options.
fn permission(state: &Entity<Island>, island: &Island, p: &Permission) -> impl IntoElement {
    let line = ToolLine::new(p);
    let show = island.card.show_command;
    let busy = island.card.busy;
    let toggle = state.clone();
    let has_hidden = line.hidden.is_some();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .id("tool-line")
                .flex()
                .gap_2()
                .child(div().flex_none().font_weight(gpui::FontWeight::MEDIUM).child(line.tool))
                .children(line.beside.map(|b| div().truncate().text_color(white(0.5)).child(b)))
                .on_click(move |_, _, cx| {
                    if has_hidden {
                        toggle.update(cx, |island, cx| {
                            island.card.show_command = !island.card.show_command;
                            cx.notify();
                        });
                    }
                }),
        )
        .children(line.hidden.filter(|_| show).map(|c| {
            div().text_size(px(SMALL)).font_family(MONO).text_color(white(0.5)).child(c)
        }))
        .children(p.options.iter().enumerate().map(|(n, option)| {
            let state = state.clone();
            let id = option.id.clone();
            item(("option", n), false)
                .child(number(n))
                .child(div().truncate().text_color(if option.behavior == "deny" { rgb(RED).into() } else { white(0.95) }).child(option.label.clone()))
                .when(busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    let id = id.clone();
                    later(&state, cx, move |i, cx| crate::respond(i, id, cx));
                })
        }))
}

/// One question at a time: a number or a click picks (toggles, on a
/// multi-select), Enter moves on and sends from the last, Skip leaves a
/// question unanswered — a real answer.
fn questions(state: &Entity<Island>, island: &Island, qs: &[Question], focus: &FocusHandle, cx: &App) -> impl IntoElement {
    let card = &island.card;
    let index = card.index.min(qs.len().saturating_sub(1));
    let q = &qs[index];
    let picked = card.picks.get(index).cloned().unwrap_or_default();
    let last = index + 1 == qs.len();
    let input = card.inputs.get(index).cloned();
    let typed = input.as_ref().map(|i| i.read(cx).text().to_string()).unwrap_or_default();
    let mut body = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .gap_2()
                .child(div().flex_1().font_weight(gpui::FontWeight::MEDIUM).child(q.question.clone()))
                .children((qs.len() > 1).then(|| div().text_size(px(ASIDE)).text_color(white(0.3)).child(format!("{} of {}", index + 1, qs.len())))),
        )
        .children(q.options.iter().enumerate().map(|(n, option)| {
            let on = picked.contains(&option.label);
            let state = state.clone();
            let label = option.label.clone();
            let multi = q.multi_select;
            item(("choice", n), on)
                .py(px(7.))
                .items_start()
                .child(number(n))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_color(white(0.95)).child(option.label.clone()))
                        .children(option.description.clone().map(|d| div().text_size(px(SMALL)).text_color(white(0.4)).child(d))),
                )
                .on_click(move |_, _, cx| toggle_pick(&state, index, label.clone(), multi, cx))
        }));
    if q.free_text {
        if card.editing && let Some(input) = input.clone() {
            body = body.child(div().px(px(10.)).h(px(32.)).flex().items_center().rounded(px(8.)).bg(white(0.14)).child(input));
        } else {
            let state = state.clone();
            body = body.child(
                item(("something-else", 0), false)
                    .h(px(32.))
                    .text_color(white(if typed.is_empty() { 0.3 } else { 0.95 }))
                    .child(if typed.is_empty() { "Something else…".to_string() } else { typed })
                    .on_click(move |_, window, cx| {
                        let input = state.update(cx, |island, cx| {
                            island.card.editing = true;
                            cx.notify();
                            island.card.inputs.get(island.card.index).cloned()
                        });
                        if let Some(input) = input {
                            let handle = input.focus_handle(cx);
                            window.focus(&handle, cx);
                        }
                    }),
            );
        }
    }
    let back = state.clone();
    let skip = state.clone();
    let next = state.clone();
    let (f1, f2) = (focus.clone(), focus.clone());
    body.child(
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .children((index > 0).then(|| {
                div().id("back").text_color(white(0.5)).hover(|s| s.text_color(white(0.9))).child("Back").on_click(move |_, window, cx| {
                    step(&back, -1, window, &f1, cx);
                })
            }))
            .child(div().flex_1())
            .child(div().id("skip").text_color(white(0.5)).hover(|s| s.text_color(white(0.9))).child("Skip").on_click(move |_, window, cx| {
                skip_question(&skip, window, &f2, cx);
            }))
            .child(
                div()
                    .id("next")
                    .px_3()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(white(1.))
                    .text_color(rgb(0x000000))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(card.busy, |d| d.opacity(0.5))
                    .child(icons::line(if last { "Send  ⏎" } else { "Next  ⏎" }, BODY, gpui::hsla(0., 0., 0., 1.), cx))
                    .on_click({
                        let focus = focus.clone();
                        move |_, window, cx| advance(&next, window, &focus, cx)
                    }),
            ),
    )
}

/// A pick on the open question. A single pick is the answer, so it lets go
/// of typed text, which would otherwise outrank it unseen.
fn toggle_pick(state: &Entity<Island>, index: usize, label: String, multi: bool, cx: &mut App) {
    let input = state.update(cx, |island, cx| {
        let card = &mut island.card;
        let Some(picks) = card.picks.get_mut(index) else { return None };
        if picks.contains(&label) {
            picks.retain(|l| l != &label);
        } else if multi {
            picks.push(label);
        } else {
            *picks = vec![label];
        }
        cx.notify();
        if multi {
            return None;
        }
        card.editing = false;
        card.inputs.get(index).cloned()
    });
    if let Some(input) = input {
        input.update(cx, |input, cx| input.clear(cx));
    }
}

/// Moves between questions, out of any text box.
fn step(state: &Entity<Island>, delta: isize, window: &mut Window, focus: &FocusHandle, cx: &mut App) {
    state.update(cx, |island, cx| {
        let card = &mut island.card;
        card.index = card.index.saturating_add_signed(delta);
        card.editing = false;
        cx.notify();
    });
    window.focus(focus, cx);
}

/// Next, or Send on the last question.
fn advance(state: &Entity<Island>, window: &mut Window, focus: &FocusHandle, cx: &mut App) {
    let (index, count) = {
        let i = state.read(cx);
        let count = match i.current() {
            Some((_, ask)) => match ask.kind {
                AskKind::Questions(qs) => qs.len(),
                AskKind::Permission(_) => 0,
            },
            None => 0,
        };
        (i.card.index, count)
    };
    if count == 0 {
        return;
    }
    if index + 1 >= count {
        later(state, cx, |i, cx| crate::answer(i, cx));
    } else {
        step(state, 1, window, focus, cx);
    }
}

/// Leaves the open question unanswered and moves on.
fn skip_question(state: &Entity<Island>, window: &mut Window, focus: &FocusHandle, cx: &mut App) {
    let input = state.update(cx, |island, _| {
        let card = &mut island.card;
        if let Some(picks) = card.picks.get_mut(card.index) {
            picks.clear();
        }
        card.inputs.get(card.index).cloned()
    });
    if let Some(input) = input {
        input.update(cx, |input, cx| input.clear(cx));
    }
    advance(state, window, focus, cx);
}

fn layout_item(state: &Entity<Island>, label: &'static str, pick: Mode, mode: Mode) -> impl IntoElement {
    let state = state.clone();
    div()
        .id(label)
        .px(px(10.))
        .py_1()
        .rounded(px(6.))
        .text_color(if pick == mode { rgb(YELLOW).into() } else { white(0.85) })
        .hover(|s| s.bg(white(0.1)))
        .child(label)
        .on_click(move |_, _, cx| later(&state, cx, move |i, cx| crate::set_mode(i, pick, cx)))
}

fn placement_menu(state: &Entity<Island>, island: &Island) -> impl IntoElement {
    let (placement, mode, shown, messages) = (island.placement, island.mode, island.transcript, state.clone());
    let item = |label: &'static str, pick: Placement| {
        let state = state.clone();
        div()
            .id(label)
            .px(px(10.))
            .py_1()
            .rounded(px(6.))
            .text_color(if pick == placement { rgb(YELLOW).into() } else { white(0.85) })
            .hover(|s| s.bg(white(0.1)))
            .child(label)
            .on_click(move |_, _, cx| later(&state, cx, move |i, cx| crate::set_placement(i, pick, cx)))
    };
    let shut = state.clone();
    div()
        // GPUI hands a click to everything under the pointer: without this,
        // a pick at the bottom also pressed Dismiss all beneath it.
        .occlude()
        .on_mouse_down_out(move |_, _, cx| {
            shut.update(cx, |island, cx| {
                island.menu = false;
                cx.notify();
            })
        })
        .absolute()
        .right(px(12. + ROOM))
        .top(px(8.))
        .flex()
        .flex_col()
        .p_1()
        .rounded_lg()
        .bg(rgb(0x1c1c1c))
        .border_1()
        .border_color(white(0.15))
        .child(item("Top of screen", Placement::Top))
        .child(item("Bottom of screen", Placement::Bottom))
        .child(div().h(px(1.)).my(px(4.)).bg(white(0.12)))
        .child(layout_item(state, "Expanded", Mode::Expanded, mode))
        .child(layout_item(state, "Compact", Mode::Compact, mode))
        .child(div().h(px(1.)).my(px(4.)).bg(white(0.12)))
        .child(
            div()
                .id("messages")
                .px(px(10.))
                .py_1()
                .rounded(px(6.))
                .text_color(if shown { rgb(YELLOW).into() } else { white(0.85) })
                .hover(|s| s.bg(white(0.1)))
                .child("Show Messages")
                .on_click(move |_, _, cx| later(&messages, cx, move |i, cx| crate::set_transcript(i, !shown, cx))),
        )
}

/// The draft: who it goes to — the title, or a new task's bar — the rows
/// typed so far, the box and Send.
fn draft_view(state: &Entity<Island>, island: &Island, history: Option<AnyElement>, cx: &App) -> AnyElement {
    let d = island.draft();
    let top = island.placement == Placement::Top;
    let listening = d.listening() || island.avatar_only(cx);
    let expanded = island.mode == Mode::Expanded;
    if listening && !expanded {
        return recording_bar(state, island, cx).into_any_element();
    }
    let head: AnyElement = match &d.target {
        Some(Target::Session(id)) => title_row(state, island, id, cx).into_any_element(),
        _ => new_task_bar(state, island, top).into_any_element(),
    };
    let groups = row_groups(d);
    // Rows above the cap fade out under the card's black.
    let overflows = d.rows_scroll.max_offset().y > px(0.);
    let rows = (!groups.is_empty()).then(|| {
        let fade = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(28.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(gpui::black(), 0.),
                gpui::linear_color_stop(gpui::black().opacity(0.), 1.),
            ));
        let list = div()
            .id("rows")
            .max_h(px(ROWS_CAP))
            .overflow_y_scroll()
            .track_scroll(&d.rows_scroll)
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(groups.into_iter().map(|ids| {
                let first = d.rows.iter().find(|r| r.id == ids[0]).expect("a row in its group");
                if first.file.is_some() {
                    return file_rows(state, d, &ids).into_any_element();
                }
                let row = first;
                let id = row.id;
                let ghost = Ghost::Text { text: row.input.read(cx).text().to_string().into(), said: row.said };
                let remove = state.clone();
                reorderable(state, div().id(("row", id as usize)), id, ghost)
                    .flex_none()
                    .flex()
                    .items_start()
                    .gap_2()
                    .p(px(8.))
                    .rounded(px(10.))
                    .bg(white(0.06))
                    .child(div().w(px(16.)).flex_none().text_color(white(0.4)).child(if row.said { "∿" } else { "›" }))
                    // A drag on the words selects them, as a text field's does; the
                    // rest of the row is its handle.
                    .child(div().flex_1().min_w_0().child(row.input.clone()).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
                    .child(
                        div()
                            .id(("remove", id as usize))
                            .flex_none()
                            .text_color(white(0.4))
                            .hover(|s| s.text_color(white(0.9)))
                            .child("✕")
                            .on_click(move |_, _, cx| later(&remove, cx, move |i, cx| crate::remove_row(i, id, cx))),
                    )
                    .into_any_element()
            }));
        div().relative().child(list).when(overflows, |d| d.child(fade))
    });
    let can_send = !d.sending && (!d.rows.is_empty() || !d.typing.read(cx).text().trim().is_empty());
    let send = {
        let state = state.clone();
        div()
            .id("send")
            .flex_none()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            // The Mac's `arrow.up.circle.fill`, dimmed as SwiftUI dims a disabled button.
            .child(icons::icon(Icon::Send, 24., white(if can_send { 1. } else { 0.5 }), cx))
            .when(can_send, |d| d.on_click(move |_, _, cx| later(&state, cx, |i, cx| crate::send(i, cx))))
    };
    // Kept in the layout while expanded records, only not drawn, so the
    // orb's place never moves under it.
    let gone = |e: gpui::Div| e.when(listening, |d| d.invisible());
    let input = div()
        .flex()
        .items_end()
        .gap_2()
        .when(!expanded, |d| d.child(mic(state, island, 24., 24.)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .py(px(2.))
                .relative()
                .child(d.typing.clone())
                // The prompt, over the box while it is empty; a plain div takes no clicks, so they reach the box.
                .when(d.typing.read(cx).text().is_empty(), |b| {
                    b.child(div().absolute().top(px(2.)).left_0().right_0().overflow_hidden().child(icons::line(&d.prompt, BODY, white(0.3), cx)))
                }),
        )
        .child(camera(state, island, cx))
        .child(send);
    let notice = island.notice.clone().map(|n| {
        let retry = d.retry_path.is_some().then(|| {
            let state = state.clone();
            div()
                .id("retry")
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(white(0.8))
                .hover(|s| s.text_color(white(1.)))
                .child("Retry")
                .on_click(move |_, _, cx| later(&state, cx, |i, cx| crate::retry_dictation(i, cx)))
        });
        div().flex().gap_2().text_size(px(ASIDE)).text_color(white(0.5)).child(n).children(retry)
    });
    shell()
        // Or a press on a row or the messages takes the keyboard from the box.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .gap(px(8.))
        .children(link_status(island).map(|l| gone(div().child(l))))
        .child(gone(div().child(head)))
        .children(history.map(|h| gone(div().child(h))))
        .children(rows.map(|r| gone(div().child(r))))
        .when(expanded, |d| d.child(orb_slot(state, island, cx)))
        .child(gone(input))
        .children(notice.map(gone))
        .into_any_element()
}

/// Expanded mode's centre: the orb in a 48pt slot, the 80pt lens orb scaled
/// down at rest and grown to its full size about its own centre while it
/// records, so starting moves nothing. Its clock shows under it on hover.
fn orb_slot(state: &Entity<Island>, island: &Island, cx: &App) -> impl IntoElement {
    const SLOT: f32 = 48.;
    const FULL: f32 = 80.;
    let listening = island.draft().listening() && !island.holding;
    let recording = island.draft().listening() || island.avatar_only(cx);
    // A held send's turn running: the face waits, smaller, for the reply.
    let shown = match (recording, island.awaiting()) {
        (true, true) => FULL * 0.7,
        (true, false) => FULL,
        (false, _) => SLOT,
    };
    let lift = (shown - SLOT) / 2.;
    let clock = (listening && (island.orb_hovered || island.camera_hovered || island.draw_hint)).then(|| {
        div()
            .absolute()
            .top(px(SLOT + 16. - 2. + 8.))
            .flex()
            .items_center()
            .gap_2()
            .px(px(8.))
            .py(px(3.))
            .rounded_full()
            .bg(rgb(0x000000))
            .when(island.orb_hovered || island.camera_hovered, |d| d.child(clock(island)))
            .children(tools(state, island, cx))
    });
    div()
        .w_full()
        .h(px(SLOT))
        .flex()
        .justify_center()
        .relative()
        .child(
            div()
                .absolute()
                .top(px(-lift))
                .size(px(shown))
                .rounded_full()
                // The lens orb's own shadow, which grounds it over the screen.
                .shadow(vec![shadow(gpui::hsla(0., 0., 0., 0.3), shown * 0.06, shown * 0.08)])
                .child(mic(state, island, shown, FULL)),
        )
        .children(clock)
}

/// Compact's recording: the orb, which stops it, and the clock.
fn recording_bar(state: &Entity<Island>, island: &Island, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(16.))
        .py(px(12.))
        .child(mic(state, island, 24., 24.))
        .when(!island.avatar_only(cx), |d| {
            d.child(clock(island)).child(div().pl(px(4.)).flex().items_center().gap_2().children(tools(state, island, cx)))
        })
}

/// What sits beside the recording's clock: how to draw on the screen, until
/// the reader has, and the camera.
fn tools(state: &Entity<Island>, island: &Island, cx: &App) -> Vec<gpui::AnyElement> {
    let mut out = Vec::new();
    if island.draw_hint {
        out.push(div().text_size(px(ASIDE)).text_color(white(0.5)).child("Hold Shift to draw").into_any_element());
    }
    out.push(camera(state, island, cx).into_any_element());
    out
}

/// The camera: a screenshot into the draft, its key shown on hover.
fn camera(state: &Entity<Island>, island: &Island, cx: &App) -> impl IntoElement {
    let (click, hover) = (state.clone(), state.clone());
    let hovered = island.camera_hovered;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .children(hovered.then(|| div().text_size(px(ASIDE)).text_color(white(0.5)).child(format!("{} Shift 2", prefs::Key::Command.label()))))
        .child(
            div()
                .id("camera")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .on_click(move |_, _, cx| later(&click, cx, crate::start_capture))
                .on_hover(move |on, _, cx| {
                    let on = *on;
                    hover.update(cx, |island, cx| {
                        island.camera_hovered = on;
                        cx.notify();
                    })
                })
                // The Mac's `camera.viewfinder` at its title3 size and tints.
                .child(icons::icon(Icon::Camera, 20., white(if hovered { 0.8 } else { 0.6 }), cx)),
        )
}

/// Rows in order, files back to back sharing one line, each text row alone;
/// a screenshot's held place draws as nothing.
fn row_groups(d: &crate::draft::Draft) -> Vec<Vec<u64>> {
    let mut out: Vec<Vec<u64>> = Vec::new();
    let mut last_file = false;
    for row in d.rows.iter().filter(|r| !r.pending) {
        let file = row.file.is_some();
        match out.last_mut() {
            Some(group) if file && last_file => group.push(row.id),
            _ => out.push(vec![row.id]),
        }
        last_file = file;
    }
    out
}

/// A row's file fitted inside `h` tall and twice that wide, as the Mac's is.
fn thumb(path: &str, size: Option<(u32, u32)>, h: f32) -> AnyElement {
    let Some((w, ih)) = size else {
        return div().w(px(16.)).text_color(white(0.4)).child("▤").into_any_element();
    };
    let k = (h / ih.max(1) as f32).min(2. * h / w.max(1) as f32);
    gpui::img(std::path::PathBuf::from(path)).w(px(w as f32 * k)).h(px(ih as f32 * k)).rounded(px(6.)).into_any_element()
}

/// The draft row under a drag, by id.
struct RowDrag(u64);

/// A row dragged by its id onto another to take its place.
fn reorderable(state: &Entity<Island>, row: gpui::Stateful<gpui::Div>, id: u64, ghost: Ghost) -> gpui::Stateful<gpui::Div> {
    let state = state.clone();
    row.on_drag(RowDrag(id), move |_, _, _, cx| cx.new(|_| ghost.clone())).on_drop(move |drag: &RowDrag, _, cx| {
        let from = drag.0;
        later(&state, cx, move |i, cx| crate::move_row(i, from, id, cx));
    })
}

/// What follows the pointer while a row is dragged: the row itself.
#[derive(Clone)]
enum Ghost {
    Text { text: SharedString, said: bool },
    File { path: SharedString, size: Option<(u32, u32)>, label: SharedString, tile: bool },
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let card = div().rounded(px(10.)).bg(gpui::hsla(0., 0., 0.1, 0.9)).p(px(8.)).flex().gap_2().text_size(px(BODY)).text_color(white(0.92));
        match self {
            Ghost::Text { text, said } => card
                .w(px(INNER))
                .items_start()
                .child(div().w(px(16.)).flex_none().text_color(white(0.4)).child(if *said { "∿" } else { "›" }))
                .child(div().flex_1().min_w_0().line_clamp(4).child(text.clone())),
            Ghost::File { path, size, label, tile: false } => {
                card.w(px(INNER)).items_center().child(thumb(path, *size, 72.)).child(div().flex_1().min_w_0().truncate().child(label.clone()))
            }
            Ghost::File { path, size, label, tile: true } => card
                .flex_col()
                .items_center()
                .child(thumb(path, *size, 56.))
                .child(div().max_w(px(TILE)).truncate().text_size(px(SMALL)).text_color(white(0.6)).child(label.clone())),
        }
    }
}

/// A file alone between text rows: its thumbnail and label; several
/// together: tiles in one strip.
fn file_rows(state: &Entity<Island>, d: &crate::draft::Draft, ids: &[u64]) -> impl IntoElement {
    let remove = |id: u64| {
        let state = state.clone();
        div()
            .id(("remove-file", id as usize))
            .flex_none()
            .text_color(white(0.4))
            .hover(|s| s.text_color(white(0.9)))
            .child("✕")
            .on_click(move |_, _, cx| later(&state, cx, move |i, cx| crate::remove_row(i, id, cx)))
    };
    let row = |id: &u64| d.rows.iter().find(|r| r.id == *id).expect("a row in its group");
    let ghost = |id: u64, tile: bool| Ghost::File {
        path: row(&id).file.clone().unwrap_or_default().into(),
        size: row(&id).size,
        label: d.label(id).into(),
        tile,
    };
    if let [id] = ids {
        return reorderable(state, div().id(("row", *id as usize)), *id, ghost(*id, false))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .p(px(8.))
            .rounded(px(10.))
            .bg(white(0.06))
            .child(thumb(row(id).file.as_deref().unwrap_or_default(), row(id).size, 72.))
            .child(div().flex_1().min_w_0().truncate().child(d.label(*id)))
            .child(remove(*id))
            .into_any_element();
    }
    div()
        .flex_none()
        .flex()
        // Wrapped, and each tile capped, so a long run of files or a long
        // name never pushes a tile and its ✕ out of the fixed-width panel.
        .flex_wrap()
        .gap_2()
        .p(px(8.))
        .rounded(px(10.))
        .bg(white(0.06))
        .children(ids.iter().map(|id| {
            reorderable(state, div().id(("row", *id as usize)), *id, ghost(*id, true))
                .max_w(px(TILE))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(div().flex().gap(px(4.)).child(thumb(row(id).file.as_deref().unwrap_or_default(), row(id).size, 56.)).child(remove(*id)))
                .child(div().max_w(px(TILE)).truncate().text_size(px(SMALL)).text_color(white(0.6)).child(d.label(*id)))
        }))
        .into_any_element()
}

/// How long the microphone has been open, m:ss; dim at 0:00 while it is still
/// opening, so the bar is whole from the press.
fn clock(island: &Island) -> impl IntoElement {
    let since = island.draft().recording_since;
    let secs = since.map_or(0, |s| s.elapsed().as_secs());
    div()
        .text_size(px(ASIDE))
        .font_weight(gpui::FontWeight::MEDIUM)
        .font_family(MONO)
        .text_color(white(0.55))
        .when(since.is_none(), |d| d.opacity(0.4))
        .child(format!("{}:{:02}", secs / 60, secs % 60))
}

/// The orb is the microphone: a click starts dictating, another stops it,
/// and it does nothing while the words are being worked out. `shown` is its
/// size on screen, `shader` the size the shader draws it at — the lens orb is
/// 80pt drawn smaller at rest, as the Mac scales it.
fn mic(state: &Entity<Island>, island: &Island, shown: f32, shader: f32) -> impl IntoElement {
    let working = island.draft().dictation == Dictation::Transcribing;
    let speaking = island.speaking();
    let (click, hover) = (state.clone(), state.clone());
    div()
        .id(("mic", shown as usize))
        .flex_none()
        .size(px(shown))
        .rounded_full()
        .child(orb(state, shown, shader))
        // Its own reply being read aloud: a click quiets it.
        .when(!working, |d| {
            d.on_click(move |_, _, cx| {
                later(&click, cx, move |i, cx| if speaking { crate::stop_voice(i, cx) } else { crate::toggle_dictation(i, cx) })
            })
        })
        .on_hover(move |on, _, cx| {
            let on = *on;
            hover.update(cx, |island, cx| {
                island.orb_hovered = on;
                cx.notify();
            })
        })
}

/// The orb itself: `orb::prism` run for this frame into an image GPUI draws,
/// or, in a bot's chat, the bot's own face listening in its place, as the Mac
/// island's `ListeningFace` (#2194). While it moves it asks for the next
/// frame; at rest it draws the last again.
fn orb(state: &Entity<Island>, shown: f32, shader: f32) -> impl IntoElement {
    let (prep, done) = (state.clone(), state.clone());
    canvas(
        move |_, window, cx| {
            let pixels = (shown * window.scale_factor()).round().max(1.) as u32;
            let (moving, image) = prep.update(cx, |island, _| {
                // A bot reading its reply aloud moves as the voice does.
                let (dictation, peak) = match island.voice.as_ref().filter(|_| island.speaking()) {
                    Some(v) => (Dictation::Recording, v.level()),
                    None => (island.draft().dictation, island.draft().peak),
                };
                let bot = island.draft().session().and_then(|id| island.bot(id));
                let face = bot.map(|b| b.avatar.clone().unwrap_or_else(|| crate::bots::Avatar::seeded(&b.id)));
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (pixels, shader as u32, face.as_ref().map(|f| (&f.shape, f.hue.to_bits(), &f.colour))).hash(&mut h);
                    h.finish()
                };
                let (frame, moving) = island.motion.frame(shader, dictation, peak);
                if !moving
                    && let Some((held, image)) = &island.orb_image
                    && *held == key
                {
                    return (false, image.clone());
                }
                let (bgra, side) = match &face {
                    Some(face) => crate::bots::face_pixels(face, pixels, crate::bots::Look::listening(&frame))
                        .unwrap_or_else(|| (vec![0; (pixels * pixels * 4) as usize], pixels)),
                    None => (crate::orb::render(&frame, pixels), pixels),
                };
                let buffer = image::RgbaImage::from_raw(side, side, bgra).expect("a square of pixels");
                let image = std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(buffer)]));
                if let Some((_, old)) = island.orb_image.replace((key, image.clone())) {
                    island.retired_images.push(old);
                }
                (moving, image)
            });
            if moving {
                window.request_animation_frame();
            }
            image
        },
        move |bounds, image, window, cx| {
            // A listening face's frame carries room to grow, painted round the same centre.
            let spare = (image.size(0).width.0 as f32 / window.scale_factor() - f32::from(bounds.size.width)).max(0.) / 2.;
            let bounds = bounds.dilate(px(spare));
            let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), image, 0, false);
            // Each frame is a new image in the window's atlas; the last ones go.
            for old in done.update(cx, |island, _| std::mem::take(&mut island.retired_images)) {
                let _ = window.drop_image(old);
            }
        },
    )
    .size(px(shown))
}

/// What is wrong with the connection, over the draft, which stays: a draft
/// written or restored while the server is away waits for it.
fn link_status(island: &Island) -> Option<impl IntoElement> {
    let (title, detail): (&str, String) = match &island.link {
        Link::Up => return None,
        Link::Connecting => ("Connecting to Dray…", String::new()),
        Link::Unreachable => ("Dray isn't running", "Open Dray to reach your tasks".into()),
        Link::Refused(why) => ("Dray turned the island away", why.clone()),
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(dot(white(0.25)))
            .child(div().flex_none().font_weight(gpui::FontWeight::SEMIBOLD).text_color(white(0.45)).child(title))
            .child(div().truncate().text_size(px(ASIDE)).text_color(white(0.3)).child(detail)),
    )
}

/// The sidebar's mark for a session: asking, running, or nothing.
fn lead_color(island: &Island, id: &str) -> Option<Hsla> {
    let asking = island.asks.attention().iter().any(|k| k == id);
    let busy = island.session(id).is_some_and(|s| s.status == "in_progress");
    if asking {
        Some(rgb(WAITING).into())
    } else if busy {
        Some(rgb(YELLOW).into())
    } else {
        None
    }
}

fn dot(color: Hsla) -> gpui::Div {
    div().flex_none().size(px(6.)).rounded_full().bg(color)
}

fn lead_mark(island: &Island, id: &str) -> Option<gpui::Div> {
    lead_color(island, id).map(dot)
}

/// The session the draft goes to. A click opens the switcher rather than
/// Dray, since a title clicked without thinking must not switch apps;
/// Ctrl-click is the deliberate way to Dray.
fn title_row(state: &Entity<Island>, island: &Island, id: &str, cx: &App) -> impl IntoElement {
    let title = island.session(id).map(|s| s.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Task".into());
    // A bot's chat: its face leads its name, which breathes while it works.
    let bot = island.bot(id);
    let busy = bot.is_some() && island.session(id).is_some_and(|s| s.status == "in_progress");
    let name = div().truncate().child(bot.map_or(title, |b| b.name.clone()));
    let name = if busy {
        name.with_animation(
            "title-busy",
            gpui::Animation::new(std::time::Duration::from_millis(1400)).repeat().with_easing(gpui::pulsating_between(0.45, 1.)),
            |d, delta| d.opacity(delta),
        )
        .into_any_element()
    } else {
        name.into_any_element()
    };
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .id("draft-title")
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(white(0.7))
                .hover(|s| s.text_color(white(1.)))
                .map(|d| match bot {
                    Some(bot) => d.child(crate::bots::bot_face(bot, 16., cx)),
                    None => d.children(lead_mark(island, id)),
                })
                .child(name)
                .on_mouse_down(MouseButton::Left, title_click(state.clone(), id.to_string(), |i, cx| crate::toggle_list(i, cx))),
        )
        .child(hints("Ctrl+N New   ↑↓ Tasks   Esc", cx))
}

fn hints(text: &str, cx: &App) -> impl IntoElement {
    icons::line(text, ASIDE, white(0.3), cx).text_size(px(ASIDE))
}

/// A bar control that opens a dropdown: the dropdown hangs from it, under the
/// bar at the top of the screen and over it at the bottom, and draws over
/// whatever it overhangs.
fn bar_button(state: &Entity<Island>, id: &'static str, menu: Menu, open: bool, top: bool, label: impl IntoElement, dropdown: impl FnOnce() -> AnyElement) -> impl IntoElement {
    let toggle = state.clone();
    div()
        .relative()
        .flex_none()
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(5.))
                .text_color(white(if open { 1. } else { 0.85 }))
                .hover(|s| s.text_color(white(1.)))
                .child(label)
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |island, cx| {
                        let d = island.draft_mut();
                        d.menu = if d.menu == Some(menu) { None } else { Some(menu) };
                        d.hovered_model = None;
                        d.want_focus = Some(Field::Typing);
                        cx.notify();
                    })
                }),
        )
        .children(open.then(|| {
            let shut = state.clone();
            deferred(
                div()
                    .occlude()
                    .absolute()
                    .left(px(-6.))
                    .map(|d| if top { d.top(px(24.)) } else { d.bottom(px(24.)) })
                    .on_mouse_down_out(move |_, _, cx| {
                        shut.update(cx, |island, cx| {
                            let d = island.draft_mut();
                            d.menu = None;
                            d.want_focus = Some(Field::Typing);
                            cx.notify();
                        })
                    })
                    .child(dropdown()),
            )
            .with_priority(1)
        }))
}

/// The dark card every dropdown is drawn on.
fn menu_card(width: f32) -> gpui::Div {
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .p(px(4.))
        .rounded(px(10.))
        .bg(gpui::hsla(0., 0., 0.12, 1.))
        .border_1()
        .border_color(white(0.1))
        .shadow(vec![shadow(gpui::hsla(0., 0., 0., 0.4), 6., 3.)])
}

fn menu_row(id: (&'static str, usize), title: String, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .px(px(8.))
        .h(px(26.))
        .rounded(px(6.))
        .hover(|s| s.bg(white(0.1)))
        .child(div().flex_1().truncate().child(title))
        .child(div().w(px(12.)).text_color(rgb(YELLOW)).child(if on { "✓" } else { "" }))
}

/// A new task's bar: agent and model, project, worktree, stance — the
/// desktop composer's, each control opening its dropdown.
fn new_task_bar(state: &Entity<Island>, island: &Island, top: bool) -> impl IntoElement {
    let d = island.draft();
    let p = &d.picks;
    let menu = d.menu;
    let model_label = p.model().map(|m| m.label.clone()).unwrap_or_else(|| "Default".into());
    let agent_label = p.agents.iter().find(|a| a.harness == p.harness).map(|a| a.label.clone()).unwrap_or_else(|| p.harness.clone());
    let effort = p.effort().map(|e| newtask::effort_label(&e).to_string());
    let stance = STANCES.iter().find(|(m, _)| *m == p.stance()).map_or("Auto", |(_, l)| *l);
    let worktree = p.worktree();
    let toggle = state.clone();
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(bar_button(
            state,
            "bar-model",
            Menu::Model,
            menu == Some(Menu::Model),
            top,
            div()
                .flex()
                .gap(px(5.))
                .child(div().text_color(white(0.5)).child(agent_label))
                .child(model_label)
                .children(effort.map(|e| div().text_color(white(0.45)).child(e))),
            || model_menu(state, island).into_any_element(),
        ))
        .child(bar_button(
            state,
            "bar-project",
            Menu::Project,
            menu == Some(Menu::Project),
            top,
            div().flex().gap(px(5.)).child(div().text_color(white(0.45)).child("▤")).child(p.project_name().unwrap_or("Project").to_string()),
            || {
                menu_card(240.)
                    .id("projects")
                    .max_h(px(MENU_ROOM - 16.))
                    .overflow_y_scroll()
                    .children(p.projects.iter().enumerate().map(|(n, project)| {
                        let (state, path) = (state.clone(), project.path.clone());
                        menu_row(("project", n), project.name.clone(), p.project.as_ref() == Some(&project.path))
                            .on_click(move |_, _, cx| {
                                let path = path.clone();
                                later(&state, cx, move |i, cx| crate::pick_project(i, path, cx))
                            })
                    }))
                    .when(p.projects.is_empty(), |d| d.child(div().p(px(8.)).text_color(white(0.4)).child("No projects")))
                    .into_any_element()
            },
        ))
        .child(
            div()
                .id("bar-worktree")
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(white(if worktree { 0.95 } else { 0.5 }))
                .child(switch(worktree))
                .child("Worktree")
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |island, cx| {
                        let d = island.draft_mut();
                        d.picks.toggle_worktree();
                        d.want_focus = Some(Field::Typing);
                        cx.notify();
                    })
                }),
        )
        .children(newtask::offers_stances(&p.harness).then(|| {
            bar_button(state, "bar-stance", Menu::Stance, menu == Some(Menu::Stance), top, stance.to_string(), || {
                menu_card(200.)
                    .children(STANCES.iter().filter(|(m, _)| newtask::honours(&p.harness, m)).enumerate().map(|(n, (mode, label))| {
                        let (state, mode) = (state.clone(), mode.to_string());
                        menu_row(("stance", n), label.to_string(), mode == p.stance()).on_click(move |_, _, cx| {
                            state.update(cx, |island, cx| {
                                let d = island.draft_mut();
                                d.picks.pick_stance(&mode);
                                d.menu = None;
                                d.want_focus = Some(Field::Typing);
                                cx.notify();
                            })
                        })
                    }))
                    .into_any_element()
            })
        }))
}

/// The worktree toggle's little switch.
fn switch(on: bool) -> impl IntoElement {
    div()
        .w(px(22.))
        .h(px(13.))
        .p(px(2.))
        .rounded_full()
        .bg(if on { rgb(YELLOW).into() } else { white(0.2) })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(9.)).rounded_full().bg(rgb(0x000000)))
}

/// The desktop's model menu: the agents on a track, the shortlist with each
/// row's effort beside it, and the hovered row's effort levels flying out.
fn model_menu(state: &Entity<Island>, island: &Island) -> impl IntoElement {
    const ROW: f32 = 26.;
    const TRACK: f32 = 30.;
    let p = &island.draft().picks;
    let list = p.shortlist();
    let picked = p.model_id();
    let hovered = island.draft().hovered_model.clone();
    let flyout = hovered.as_ref().and_then(|id| list.iter().position(|m| &m.id == id)).and_then(|i| {
        let m = list[i];
        (!m.efforts.is_empty()).then(|| {
            let current = p.effort_of(m);
            let model = m.id.clone();
            deferred(
                menu_card(140.)
                    .absolute()
                    .left(px(MODEL_MENU + 4.))
                    .top(px(4. + TRACK + i as f32 * ROW))
                    .children(m.efforts.iter().enumerate().map(|(n, level)| {
                        let (state, model, level) = (state.clone(), model.clone(), level.clone());
                        menu_row(("effort", n), newtask::effort_label(&level).to_string(), current.as_deref() == Some(level.as_str()))
                            .on_click(move |_, _, cx| {
                                state.update(cx, |island, cx| {
                                    let d = island.draft_mut();
                                    d.picks.pick_model(&model);
                                    d.picks.pick_effort(&model, &level);
                                    d.menu = None;
                                    d.want_focus = Some(Field::Typing);
                                    cx.notify();
                                })
                            })
                    })),
            )
            .with_priority(2)
        })
    });
    let track = div().h(px(TRACK)).flex().items_center().gap(px(4.)).px(px(4.)).children(
        p.agents.iter().filter(|a| a.available).enumerate().map(|(n, agent)| {
            let (state, harness) = (state.clone(), agent.harness.clone());
            let on = agent.harness == p.harness;
            div()
                .id(("agent", n))
                .px(px(8.))
                .h(px(22.))
                .flex()
                .items_center()
                .rounded_full()
                .text_size(px(ASIDE))
                .bg(white(if on { 0.2 } else { 0.06 }))
                .hover(|s| s.bg(white(0.14)))
                .child(agent.label.clone())
                .on_click(move |_, _, cx| {
                    let harness = harness.clone();
                    later(&state, cx, move |i, cx| {
                        i.update(cx, |island, cx| {
                            let d = island.draft_mut();
                            d.picks.pick_harness(&harness);
                            d.hovered_model = None;
                            cx.notify();
                        });
                        crate::load_models(i, cx);
                    })
                })
        }),
    );
    menu_card(MODEL_MENU)
        .relative()
        .child(track)
        .children(list.iter().enumerate().map(|(n, m)| {
            let (pick, hover) = (state.clone(), state.clone());
            let (id, hover_id) = (m.id.clone(), m.id.clone());
            let effort = p.effort_of(m).map(|e| newtask::effort_label(&e).to_string());
            div()
                .id(("model", n))
                .flex()
                .items_center()
                .gap_2()
                .px(px(8.))
                .h(px(ROW))
                .rounded(px(6.))
                .hover(|s| s.bg(white(0.1)))
                .child(div().flex_1().truncate().child(m.label.clone()))
                .children(effort.map(|e| div().text_color(white(0.4)).child(e)))
                .child(div().w(px(12.)).text_color(rgb(YELLOW)).child(if m.id == picked { "✓" } else { "" }))
                .on_hover(move |on, _, cx| {
                    if *on {
                        let id = hover_id.clone();
                        hover.update(cx, |island, cx| {
                            island.draft_mut().hovered_model = Some(id);
                            cx.notify();
                        })
                    }
                })
                .on_click(move |_, _, cx| {
                    pick.update(cx, |island, cx| {
                        let d = island.draft_mut();
                        d.picks.pick_model(&id);
                        d.menu = None;
                        d.want_focus = Some(Field::Typing);
                        cx.notify();
                    })
                })
        }))
        .when(list.is_empty(), |d| d.child(div().p(px(8.)).text_color(white(0.4)).child("No models")))
        .children(flyout)
}

/// A switcher row and the gap under it, and the list's height at its tallest.
const ROW: f32 = 34.;
const LIST: f32 = 5. * 32. + 14.;

/// The switcher's rows in view at a scroll `offset`, out of `count`. Clamped
/// as the scroll box clamps, so a search that shortens the list never draws a
/// frame of rows that are gone.
fn in_view(count: usize, offset: f32) -> std::ops::Range<usize> {
    let most = (count as f32 * ROW + 4. - LIST).max(0.);
    let top = (-offset).clamp(0., most);
    let first = (top / ROW) as usize;
    first..(((top + LIST) / ROW).ceil() as usize).min(count)
}

/// The least scroll that puts row `n` in view, from `offset`.
pub fn scroll_to_row(n: usize, offset: f32) -> f32 {
    let top = n as f32 * ROW;
    offset.min(LIST - (top + ROW - 2.)).max(-top).min(0.)
}

/// The switcher: a search over the sessions, newest first, five rows in view.
/// Rows out of view are left out: a working bot's dots redraw it every frame.
fn switcher(state: &Entity<Island>, island: &Island, glass: bool, cx: &App) -> SwitcherCard {
    let d = island.draft();
    let current = d.session().map(str::to_string);
    let listed = island.listed(cx);
    let count = listed.len();
    let shown = in_view(count, d.list_scroll.offset().y.as_f32());
    let first = shown.start;
    let rows: Vec<SwitcherRow> = listed[shown]
        .iter()
        .map(|s| {
            let bot = island.bot(&s.session_id);
            SwitcherRow {
                id: s.session_id.clone(),
                // A bot's chat shows its face and name, and no project, which would be its folder's id.
                title: bot.map_or_else(|| s.title.clone(), |b| b.name.clone()),
                project: if bot.is_some() { String::new() } else { s.project().to_string() },
                mark: if bot.is_some() { None } else { lead_color(island, &s.session_id) },
                face: bot.map(|b| crate::bots::bot_face(b, 20., cx)),
                working: bot.is_some() && s.status == "in_progress",
            }
        })
        .collect();
    let state = state.clone();
    let search = d.search.clone();
    let scroll = d.list_scroll.clone();
    let mark = icons::icon(Icon::Search, 14., white(0.4), cx);
    let hint = hints("↑↓ navigate   ⏎ select", cx).into_any_element();
    SwitcherCard { state, search, current, rows, first, count, glass, scroll, mark, hint }
}

struct SwitcherRow {
    id: String,
    title: String,
    project: String,
    mark: Option<Hsla>,
    face: Option<AnyElement>,
    /// A bot at work, which shows the app's typing dots.
    working: bool,
}

/// Held as its parts so the frame can put it above or below the card.
struct SwitcherCard {
    state: Entity<Island>,
    search: Entity<crate::input::TextInput>,
    current: Option<String>,
    /// The rows in view, the first of them `first` of `count`.
    rows: Vec<SwitcherRow>,
    first: usize,
    count: usize,
    glass: bool,
    scroll: gpui::ScrollHandle,
    /// The search's magnifier and the keys' hint, drawn where the app is at hand.
    mark: AnyElement,
    hint: AnyElement,
}

impl IntoElement for SwitcherCard {
    type Element = gpui::AnyElement;

    fn into_element(self) -> Self::Element {
        div()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .border_1()
            .border_color(white(0.12))
            .when(self.glass, |d| d.rounded(px(16.)).shadow(vec![shadow(gpui::hsla(0., 0., 0., 0.35), 5., 2.)]))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(12.))
                    .py(px(10.))
                    .child(self.mark)
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .child(self.hint),
            )
            .child(
                div()
                    .id("switcher")
                    .max_h(px(LIST))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .px(px(6.))
                    .pb(px(6.))
                    .when(self.count > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .h(px(self.count as f32 * ROW - 2.))
                                .pt(px(self.first as f32 * ROW))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(self.rows.into_iter().zip(self.first..).map(|(SwitcherRow { id, title, project, mark, face, working }, n)| {
                                    let on = self.current.as_deref() == Some(id.as_str());
                                    let state = self.state.clone();
                                    div()
                                        .id(("task", n))
                                        .flex_none()
                                        .h(px(32.))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .rounded(px(8.))
                                        .when(on, |d| d.bg(white(0.1)))
                                        .hover(|s| s.bg(white(0.08)))
                                        .children(mark.map(dot))
                                        .children(face.map(|f| div().flex_none().mr(px(2.)).child(f)))
                                        .child(div().flex_1().truncate().text_color(white(if on { 0.95 } else { 0.8 })).child(if title.is_empty() { "Untitled".to_string() } else { title }))
                                        .when(working, |d| d.child(typing_dots(&id)))
                                        .child(div().flex_none().text_size(px(ASIDE)).text_color(white(0.35)).child(project))
                                        .on_click(move |_, _, cx| {
                                            let id = id.clone();
                                            later(&state, cx, move |i, cx| crate::choose(i, Some(id), cx))
                                        })
                                })),
                        )
                    })
                    .when(self.count == 0, |d| d.child(div().h(px(64.)).flex().items_center().justify_center().text_color(white(0.4)).child("No tasks"))),
            )
            .into_any_element()
    }
}

/// How many tasks wait on the reader, or with none the done pill. Resting the
/// pointer on it opens the cards, as does a click. One bot's news carries its
/// face in a disc joined to the pill, the Mac's #1279 (`fluid`).
pub struct Pill {
    pub island: Entity<Island>,
    /// The bot whose disc is easing out, since when, and whether the desktop
    /// asks for no motion. Made with the window, so each showing eases again.
    pub emerge: Option<(String, std::time::Instant, bool)>,
}

impl Pill {
    /// How far out `bot`'s disc is, asking for the next frame while it moves.
    fn emerge(&mut self, bot: Option<&crate::bots::Bot>, window: &Window) -> f32 {
        let Some(bot) = bot else {
            self.emerge = None;
            return 1.;
        };
        // Out again for another bot, as the Mac's `.task(id:)` does.
        if self.emerge.as_ref().is_none_or(|(id, ..)| *id != bot.id) {
            self.emerge = Some((bot.id.clone(), std::time::Instant::now(), fluid::still()));
        }
        let Some((_, since, still)) = &self.emerge else { return 1. };
        if *still {
            return 1.;
        }
        let t = since.elapsed();
        if t < fluid::SETTLED {
            window.request_animation_frame();
        }
        fluid::emerge(t.as_secs_f32())
    }
}

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let island = self.island.read(cx);
        let count = island.asks.attention().len();
        // Cards come first; with none waiting, the pill is the done pill.
        let done = count == 0 && !island.done.is_empty();
        // One bot's news: its face rides beside the pill.
        let bot = if done {
            (island.done.len() == 1).then(|| island.bot(&island.done[0])).flatten()
        } else {
            (count == 1).then(|| island.asks.attention().first().and_then(|k| island.bot(k))).flatten()
        }
        .cloned();
        // Without a compositor the window is square and opaque, with no room
        // for a disc, so the face leads inside the pill instead.
        let fluid = island.glass && bot.is_some();
        let e = self.emerge(bot.as_ref().filter(|_| fluid), window);
        let island = self.island.read(cx);
        let text = format!("{count} {} attention", if count == 1 { "task needs" } else { "tasks need" });
        let (glass, top, glowing) = (island.glass, island.placement == Placement::Top, island.glowing);
        let (side, drop) = (fluid && !top, fluid && top);
        let open = self.island.clone();
        let fit = self.island.clone();
        // A bot's waiting notice is yellow, and wins where both apply, as on the app's rail.
        let waiting = done && island.done.iter().any(|id| island.notes.contains_key(id));
        let glow = gpui::rgb(if done && !waiting { UNREAD } else { WAITING });
        let edge = glowing.then(|| gpui::Hsla { a: 0.25, ..glow.into() });
        let halo = gpui::Hsla { a: 0.45, ..glow.into() };
        let r = fluid::RADIUS;
        // Where the disc sits off the pill's top left; a dropped one off its
        // bottom middle, since the pill's size is only known at layout.
        let (c, _) = if side {
            fluid::side_disc(gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(px(400.), px(2. * r))), e)
        } else {
            fluid::drop_disc(gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(px(0.), px(0.))), e)
        };
        let at_disc = move |d: gpui::Div, size: f32| {
            if side {
                d.absolute().left(px(c.x - size / 2.)).top(px(c.y - size / 2.))
            } else {
                d.absolute().left(gpui::relative(0.5)).ml(px(-size / 2.)).top(gpui::relative(1.)).mt(px(c.y - size / 2.))
            }
        };
        let face_size = r * 1.4;
        let disc = bot
            .as_ref()
            .filter(|_| fluid)
            .map(|b| at_disc(div(), face_size).opacity(e.clamp(0., 1.)).child(crate::bots::bot_face(b, face_size, cx)));
        // GPUI blurs boxes alone, so the lit edge's halo is the pill's and the disc's own.
        let halos = (fluid && glowing).then(|| {
            let ring = at_disc(div(), 2. * r).size(px(2. * r)).rounded_full().shadow(vec![shadow(halo, 5., 0.)]);
            let pill = side.then(|| {
                div().absolute().top_0().bottom_0().right_0().left(px(fluid::SLOT)).rounded(px(r)).shadow(vec![shadow(halo, 5., 0.)])
            });
            pill.into_iter().chain([ring])
        });
        let shape = fluid.then(|| {
            canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    if side {
                        fluid::paint_side(window, b, e, edge);
                    } else {
                        fluid::paint_drop(window, b, e, edge);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        });
        let inside = bot.as_ref().filter(|_| !fluid).map(|b| crate::bots::bot_face(b, 16., cx));
        let face = div()
            .relative()
            .flex()
            .when(!done, |d| d.items_center().gap_2())
            .px(px(16.))
            .py(px(10.))
            .when(side, |d| d.pl(px(16. + fluid::SLOT)).min_h(px(2. * r)))
            .when(glass && top, |d| d.min_w(px(200.)).justify_center())
            .text_size(px(BODY))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(white(0.92))
            .map(|d| match (glass, top) {
                (true, true) => d.bg(rgb(0x000000)).rounded_b(px(16.)),
                // Pill and disc are one shape, which the canvas draws.
                (true, false) if side => d,
                (true, false) => d.bg(rgb(0x000000)).rounded(px(20.)),
                (false, _) => d.bg(rgb(0x000000)),
            })
            .when(glowing && !side, |d| {
                let d = if glass && top { d.border_l_1().border_r_1().border_b_1() } else { d.border_1() };
                d.border_color(gpui::Hsla { a: 0.25, ..glow.into() }).when(glass, |d| d.shadow(vec![shadow(halo, 5., 0.)]))
            })
            .children(halos.into_iter().flatten())
            .children(shape)
            .map(|d| {
                if done {
                    return d.child(done_face(&self.island, island, inside, cx));
                }
                d.child(inside.unwrap_or_else(|| div().size(px(6.)).rounded_full().bg(glow).into_any_element())).child(text)
            })
            .children(disc);
        // The pointer and a click take the dropped disc too, which hangs below the pill.
        let hit = div()
            .id("pill")
            .flex()
            .flex_col()
            .child(face)
            .when(drop, |d| d.child(div().h(px(fluid::DROP))))
            .map(|d| {
                if done {
                    return d.on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        let hovered = *hovered;
                        later(&this.island, cx, move |i, cx| crate::done_hovered(i, hovered, cx));
                    }));
                }
                d.on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    let hovered = *hovered;
                    later(&this.island, cx, move |i, cx| crate::pill_hovered(i, hovered, cx));
                }))
                .on_click(move |_, _, cx| {
                    later(&open, cx, |i, cx| {
                        if i.read(cx).window.is_none() {
                            crate::open(i, cx);
                        }
                    })
                })
            });
        let frame = div()
            .flex_none()
            .relative()
            .flex()
            .when(glass, |d| d.px(px(ROOM)).pb(px(ROOM)).when(!top, |d| d.pt(px(ROOM))))
            .child(hit)
            .when(glass && top, |d| {
                let black = gpui::hsla(0., 0., 0., 1.);
                d.child(ear(true, black)).child(ear(false, black))
            });
        div()
            // The window hugs the words: its first child is the frame.
            .on_children_prepainted(move |bounds, window, cx| {
                let Some(frame) = bounds.first() else { return };
                let (w, h) = (frame.size.width.as_f32().ceil(), frame.size.height.as_f32().ceil());
                let now = window.bounds().size;
                if (w - now.width.as_f32()).abs() > 1. || (h - now.height.as_f32()).abs() > 1. {
                    later(&fit, cx, move |i, cx| crate::fit(i, true, w, h, cx));
                }
            })
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .when(!glass, |d| d.bg(rgb(0x000000)))
            .child(frame)
    }
}

/// One session on the done pill: finished, or a bot's tasks waiting on the reader.
struct DoneItem {
    id: String,
    /// A bot's name, else the session's title.
    title: String,
    /// Said in place of "Done": a bot's "2 tasks waiting on you".
    note: Option<String>,
    /// The tasks behind the note, which the pill grows into under the pointer.
    rows: Vec<crate::bots::WaitingTask>,
    bot: Option<crate::bots::Bot>,
}

/// Sessions finished, in place of Dray's banner, newest first: the Mac's
/// `DonePill`. One names itself and offers Open in app; several are a count
/// that, under the pointer, grows a row each, five tall and then scrolling.
/// A bot's waiting notice grows its card's rows, and several bots waiting
/// share one pill, grouped under each bot. A title opens the island on it.
/// `lead` is a bot's face where there is no disc to carry it.
fn done_face(state: &Entity<Island>, island: &Island, lead: Option<AnyElement>, cx: &App) -> impl IntoElement {
    const ROW: f32 = 26.;
    let items: Vec<DoneItem> = island
        .done
        .iter()
        .rev()
        .map(|id| {
            let bot = island.bot(id).cloned();
            DoneItem {
                id: id.clone(),
                title: bot.as_ref().map_or_else(|| island.title(id), |b| b.name.clone()),
                note: island.notes.get(id).cloned(),
                rows: island.waiting.get(id).cloned().unwrap_or_default(),
                bot,
            }
        })
        .collect();
    let waiting = items.iter().any(|i| i.note.is_some());
    let tint = rgb(if waiting { WAITING } else { UNREAD });
    let cards = items.iter().any(|i| !i.rows.is_empty());
    let one = items.len() == 1;
    let headline = crate::bots::headline(&items.iter().map(|i| (i.note.as_deref(), i.rows.len())).collect::<Vec<_>>());
    let first = items[0].id.clone();
    let title = |id: &str, name: &str, cap: f32, key: &str| {
        let (state, id) = (state.clone(), id.to_string());
        div()
            .id(gpui::SharedString::from(format!("done-title-{key}")))
            .min_w_0()
            .max_w(px(cap))
            .truncate()
            .font_weight(gpui::FontWeight::NORMAL)
            .text_color(white(0.55))
            .hover(|s| s.text_color(white(0.95)))
            .child(name.to_string())
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let id = id.clone();
                later(&state, cx, move |i, cx| crate::open_done(i, id, cx))
            })
    };
    let in_app = |id: &str, chord: bool, key: &str| {
        let (state, id) = (state.clone(), id.to_string());
        div()
            .id(gpui::SharedString::from(format!("done-app-{key}")))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .h(px(22.))
            .rounded_full()
            .bg(white(0.12))
            .hover(|s| s.bg(white(0.22)))
            .text_size(px(SMALL))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(white(1.))
            .child("Open in app")
            // Super+⏎ opens the newest alone, so only its button names the chord.
            .when(chord, |d| d.child(icons::line(&format!("{} ⏎", prefs::Key::Command.label()), SMALL, white(0.45), cx)))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let id = id.clone();
                later(&state, cx, move |i, cx| crate::open_done_in_app(i, id, cx))
            })
    };
    let open_first = state.clone();
    let expanded = island.done_expanded && (!one || cards);
    let head = div()
        .id("done-head")
        .flex()
        .items_center()
        .gap_2()
        // Centred over the grown cards, so its margins match theirs.
        .when(expanded && cards, |d| d.w_full().justify_center())
        .child(lead.unwrap_or_else(|| div().flex_none().size(px(6.)).rounded_full().bg(tint).into_any_element()))
        .child(div().flex_none().text_color(white(1.)).child(headline))
        // Several are a count alone; their titles wait for the pointer. A
        // bot's face says whose it is, so its name would say it twice.
        .when(one, |d| {
            let i = &items[0];
            d.when(i.bot.is_none(), |d| d.child(title(&i.id, &i.title, if i.note.is_none() { 240. } else { 160. }, "head")))
                .child(in_app(&i.id, true, "head"))
        })
        .on_click(move |_, _, cx| {
            let id = first.clone();
            later(&open_first, cx, move |i, cx| crate::open_done(i, id, cx))
        });
    let line = |i: &DoneItem| {
        div()
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .children(i.bot.as_ref().map(|b| crate::bots::bot_face(b, 16., cx)))
            .child(title(&i.id, &i.title, if i.note.is_none() { 240. } else { 120. }, &i.id))
            .when(i.note.is_some(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(ASIDE))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(rgb(WAITING))
                        .child(crate::bots::headline_one(i.note.as_deref(), i.rows.len())),
                )
            })
            .child(div().flex_1())
            .child(in_app(&i.id, false, &i.id))
    };
    let group = |i: &DoneItem, first: bool| {
        div()
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .when(!first, |d| d.mt(px(6.)))
            .children(i.bot.as_ref().map(|b| crate::bots::bot_face(b, 16., cx)))
            .child(title(&i.id, &i.title, 240., &i.id))
            .child(div().flex_1())
            .child(in_app(&i.id, false, &i.id))
    };
    let list = expanded.then(|| {
        div()
            .id("done-list")
            .w(px(if cards { 440. } else { 360. } - 32.))
            // The window never outgrows the work area, so a short screen takes
            // the header, padding and a dropped disc off the cards' cap.
            .max_h(px(if cards { BODY_CAP.min(crate::work_height(cx) - 140.).max(5. * ROW) } else { 5. * ROW }))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(if cards { 4. } else { 0. }))
            .children(items.iter().enumerate().flat_map(|(n, i)| {
                // One item's own line is the pill's header already.
                let label = (!one).then(|| if i.rows.is_empty() { line(i).into_any_element() } else { group(i, n == 0).into_any_element() });
                label.into_iter().chain(i.rows.iter().map(|t| waiting_card(state, island, &i.id, t, cx))).collect::<Vec<_>>()
            }))
    });
    div().flex().flex_col().gap(px(if cards { 8. } else { 6. })).child(head).children(list)
}

/// The app's `--accent-merge`.
const MERGE_GREEN: u32 = 0x238636;

/// A waiting task as the bot chat's card draws it: face, title, PR and age,
/// and under them its bot's line for the reader. A click brings Dray forward
/// on the task; a ready PR lands from here, Merge then the method.
fn waiting_card(state: &Entity<Island>, island: &Island, chat: &str, task: &crate::bots::WaitingTask, cx: &App) -> AnyElement {
    let merge = island.merges.get(&task.id).cloned().unwrap_or_default();
    // Read live where this island holds the task, since the bot may write it
    // after the notice; drawn only while newer than the task's last move.
    let need = match island.session(&task.id) {
        Some(s) => s
            .need
            .as_ref()
            .filter(|n| matches!((crate::bots::parse_time(&n.at), crate::bots::parse_time(&s.modified)), (Some(at), Some(moved)) if at >= moved))
            .map(|n| n.text.clone()),
        None => task.need.clone(),
    };
    // Another machine's task names its repo `dray://<machine>/<path>`, which
    // this computer's server cannot merge in; its card opens it in Dray instead.
    let mergeable = task.ready && task.pr.is_some() && !task.project_path.starts_with("dray://");
    let id = task.id.clone();
    let title = if task.title.is_empty() { "Untitled".to_string() } else { task.title.clone() };
    let top = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(22.))
        .child(div().min_w_0().truncate().text_size(px(BODY)).font_weight(gpui::FontWeight::MEDIUM).text_color(white(0.92)).child(title))
        .children(task.pr.as_ref().map(|pr| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(2.))
                .text_size(px(ASIDE))
                .text_color(white(0.5))
                .child(crate::bots::pr_glyph(pr, 12., cx))
                .child(format!("#{}", pr.number))
        }))
        .child(div().flex_1().min_w(px(4.)))
        .when(mergeable, |d| d.children(merge_control(state, chat, &task.id, &merge)))
        .children(crate::bots::short_age(&task.modified).map(|age| div().flex_none().text_size(px(SMALL)).text_color(white(0.35)).child(age)));
    let under: Option<AnyElement> = match (&need, task.ready) {
        (Some(need), _) => Some(div().text_size(px(ASIDE)).text_color(white(0.6)).line_clamp(2).child(need.clone()).into_any_element()),
        // The bot is still reading the task; its line lands here.
        (None, false) => Some(
            div()
                .w(px(160.))
                .h(px(9.))
                .my(px(3.))
                .rounded_full()
                .bg(white(0.14))
                .with_animation(
                    gpui::SharedString::from(format!("need-{id}")),
                    gpui::Animation::new(std::time::Duration::from_millis(1400)).repeat().with_easing(gpui::pulsating_between(0.4, 1.)),
                    |d, delta| d.opacity(delta),
                )
                .into_any_element(),
        ),
        (None, true) => None,
    };
    let open = state.clone();
    div()
        .id(gpui::SharedString::from(format!("waiting-{id}")))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(10.))
        .bg(white(0.08))
        .hover(|s| s.bg(white(0.13)))
        .font_weight(gpui::FontWeight::NORMAL)
        // Seeded by the task, as the app's row draws it.
        .child(crate::bots::face(&task.id, None, 26., cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(top)
                .children(under)
                // Drawn, not a tooltip: the pill's window never takes focus.
                .children(merge.failed.map(|why| div().text_size(px(ASIDE)).text_color(rgb(RED)).line_clamp(3).child(why))),
        )
        .on_click(move |_, _, cx| {
            let id = id.clone();
            later(&open, cx, move |i, cx| crate::open_waiting(i, id, cx))
        })
        .into_any_element()
}

/// Merge, then the method as the confirm: a repo may allow only some, and
/// the pill's window takes no menu. Squash, the default, is filled, last.
fn merge_control(state: &Entity<Island>, chat: &str, task_id: &str, merge: &crate::MergeState) -> Vec<AnyElement> {
    let pill = |label: &'static str, key: &str, filled: bool| {
        div()
            .id(gpui::SharedString::from(format!("{key}-{task_id}")))
            .flex_none()
            .flex()
            .items_center()
            .px(px(10.))
            .h(px(22.))
            .rounded_full()
            .bg(if filled { rgb(MERGE_GREEN).into() } else { white(0.14) })
            .hover(|s| s.opacity(0.85))
            .text_size(px(ASIDE))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(white(1.))
            .child(label)
    };
    if !merge.confirming {
        let (state, task) = (state.clone(), task_id.to_string());
        let label = if merge.merging { "Merging…" } else { "Merge" };
        return vec![
            pill(label, "merge", true)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let task = task.clone();
                    later(&state, cx, move |i, cx| {
                        // One merge at a time per card.
                        if !i.read(cx).merges.get(&task).is_some_and(|m| m.merging) {
                            crate::set_merge(i, &task, |m| *m = crate::MergeState { confirming: true, ..Default::default() }, cx)
                        }
                    })
                })
                .into_any_element(),
        ];
    }
    let cancel = {
        let (state, task) = (state.clone(), task_id.to_string());
        div()
            .id(gpui::SharedString::from(format!("cancel-{task_id}")))
            .flex_none()
            .text_size(px(ASIDE))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(white(0.55))
            .hover(|s| s.text_color(white(0.9)))
            .child("Cancel")
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let task = task.clone();
                later(&state, cx, move |i, cx| crate::set_merge(i, &task, |m| m.confirming = false, cx))
            })
            .into_any_element()
    };
    let methods = [("rebase", "Rebase"), ("merge", "Merge"), ("squash", "Squash")];
    std::iter::once(cancel)
        .chain(methods.into_iter().map(|(method, label)| {
            let (state, chat, task) = (state.clone(), chat.to_string(), task_id.to_string());
            pill(label, method, method == "squash")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let (chat, task) = (chat.clone(), task.clone());
                    later(&state, cx, move |i, cx| crate::merge_waiting(i, chat, task, method, cx))
                })
                .into_any_element()
        }))
        .collect()
}

/// The app's `TypingDots`: what a bot shows while it works, in place of the
/// task's running mark — three dots lifting in turn, a 1.2s cycle.
fn typing_dots(key: &str) -> impl IntoElement {
    div().flex_none().flex().items_center().gap(px(2.)).children((0..3).map(|n| {
        div().relative().size(px(4.)).rounded_full().bg(white(0.5)).with_animation(
            gpui::SharedString::from(format!("dots-{key}-{n}")),
            gpui::Animation::new(std::time::Duration::from_millis(1200)).repeat(),
            move |d, delta| {
                // The CSS `typing-dot` keyframes: up at 30%, back at 60%, rest after.
                let p = (delta - n as f32 * 0.16 / 1.2).rem_euclid(1.);
                let k = if p < 0.3 {
                    p / 0.3
                } else if p < 0.6 {
                    (0.6 - p) / 0.3
                } else {
                    0.
                };
                let k = k * k * (3. - 2. * k);
                d.opacity(0.35 + 0.65 * k).top(px(-2. * k))
            },
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switcher_builds_only_the_rows_in_view() {
        assert_eq!(in_view(0, 0.), 0..0);
        assert_eq!(in_view(3, 0.), 0..3);
        assert_eq!(in_view(800, 0.), 0..6);
        assert_eq!(in_view(800, -340.), 10..16);
        // Scrolled further than a shortened list reaches: its last rows, not none.
        assert_eq!(in_view(10, -9000.), 5..10);
        assert_eq!(in_view(800, -9e9).end, 800);
    }

    #[test]
    fn arrowing_scrolls_only_as_far_as_the_row() {
        assert_eq!(scroll_to_row(0, 0.), 0.);
        assert_eq!(scroll_to_row(4, 0.), 0.);
        // The sixth row's foot on the list's.
        assert_eq!(scroll_to_row(5, 0.), LIST - (6. * ROW - 2.));
        // Back up to a row above: its top on the list's.
        assert_eq!(scroll_to_row(2, -340.), -68.);
        assert_eq!(scroll_to_row(11, -340.), -340.);
    }
}
