//! A finished reply on screen in place of the done pill, a Labs switch: each
//! bot's messages one under another beside its face, a task's under its
//! title, a few at a time, the rest waiting for room. The Mac island's
//! `Bubbles.swift`; its rules hold here.
//!
//! One window across the top of the screen, clear but for the bubbles. It
//! takes the mouse only while the pointer is over a bubble, so a click
//! anywhere else reaches what is under it.

use crate::Island;
use crate::orb::Dictation;
use gpui::{
    AnyElement, App, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent,
    TouchPhase, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, canvas, div,
    point, prelude::*, px, rgb,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const PER_BOT: usize = 3;
pub const ON_SCREEN: usize = 4;
/// The bot's face beside its first bubble, and the room between them.
const FACE: f32 = 56.;
const GUTTER: f32 = 8.;
/// Thrown past this, a bubble goes; short of it, it settles back.
const THROW_AT: f32 = 80.;
/// How far a thrown bubble travels as it fades out.
const OFFSCREEN: f32 = 520.;
/// `.user-bubble`'s dark blue, `oklch(0.562 0.17 252)`, as the Mac's bubble fills it.
const BLUE: u32 = 0x0076d4;
/// Arriving and leaving: a bubble fades in, and out once its time is up.
const ENTER: Duration = Duration::from_millis(240);
const LEAVE: Duration = Duration::from_millis(400);

#[derive(Clone, Debug)]
pub struct Message {
    pub id: u64,
    pub key: String,
    /// The bot whose chat or task this is; `None` for a task no bot runs,
    /// which shows its title instead.
    pub bot: Option<String>,
    pub title: String,
    pub text: String,
    /// On screen since, once it found room: its clock starts then.
    shown_at: Option<Instant>,
    /// Sideways travel from a drag or a swipe, and where it is easing to.
    offset: f32,
    ease: Option<Ease>,
    /// Its time is up, or it was thrown: fading out since.
    leaving: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
struct Ease {
    from: f32,
    to: f32,
    at: Instant,
    took: Duration,
}

impl Ease {
    fn now(&self) -> (f32, bool) {
        let t = (self.at.elapsed().as_secs_f32() / self.took.as_secs_f32()).min(1.);
        let e = 1. - (1. - t).powi(3);
        (self.from + (self.to - self.from) * e, t >= 1.)
    }
}

impl Message {
    /// One group a bot, or a task: a bot's own tasks sit under its face.
    fn group(&self) -> &str {
        self.bot.as_deref().unwrap_or(&self.key)
    }

    /// Long enough to read at 200 words a minute, and a few seconds to notice it first.
    pub fn lasts(&self) -> Duration {
        lasts(&self.text)
    }

    fn offset(&self) -> f32 {
        self.ease.map_or(self.offset, |e| e.now().0)
    }

    fn opacity(&self) -> f32 {
        let swiped = 1. - (self.offset().abs() / OFFSCREEN).min(1.);
        let entering = self.shown_at.map_or(0., |at| (at.elapsed().as_secs_f32() / ENTER.as_secs_f32()).min(1.));
        let leaving = self.leaving.map_or(1., |at| 1. - (at.elapsed().as_secs_f32() / LEAVE.as_secs_f32()).min(1.));
        swiped * entering * leaving
    }
}

pub fn lasts(text: &str) -> Duration {
    let words = text.split_whitespace().count() as f32;
    Duration::from_secs_f32((words * 0.3 + 4.).clamp(6., 60.))
}

/// A press on a bubble, followed until the mouse goes up.
#[derive(Clone, Copy, Debug)]
struct Press {
    id: u64,
    x: f32,
    last_dx: f32,
}

#[derive(Default)]
pub struct Bubbles {
    /// One queue a group, in the order each first spoke.
    queues: Vec<Vec<Message>>,
    next: u64,
    /// The newest reply of each session's running turn, and whether Dray itself opened it.
    replies: HashMap<String, String>,
    kicked: HashMap<String, bool>,
    press: Option<Press>,
    /// A trackpad swipe under way: the bubble, and when it last moved.
    swipe: Option<(u64, Instant, f32)>,
}

impl Bubbles {
    pub fn is_empty(&self) -> bool {
        self.queues.is_empty()
    }

    /// What fits, by group: each queue's oldest, three a group and four in
    /// all, earlier groups first.
    pub fn shown(&self) -> Vec<&[Message]> {
        let mut room = ON_SCREEN;
        self.queues
            .iter()
            .filter_map(|q| {
                let take = q.len().min(PER_BOT).min(room);
                room -= take;
                (take > 0).then(|| &q[..take])
            })
            .collect()
    }

    /// The reply a main-thread turn ended on, once it ends; `None` for
    /// anything else, and for a turn Dray opened itself (a greeting, a
    /// review), which nobody is waiting on.
    pub fn finished(&mut self, key: &str, turn: &crate::server::Turn) -> Option<String> {
        use crate::server::Turn;
        match turn {
            Turn::Prompt { kickoff, .. } => {
                self.kicked.insert(key.to_string(), *kickoff);
                self.replies.remove(key);
                None
            }
            Turn::Text(text) if !text.trim().is_empty() => {
                self.replies.insert(key.to_string(), text.clone());
                None
            }
            Turn::Text(_) => None,
            Turn::Ended { failed, final_text } => {
                let text = self.replies.remove(key).or_else(|| final_text.clone()).filter(|t| !t.trim().is_empty());
                if *failed || self.kicked.get(key) == Some(&true) {
                    return None;
                }
                text
            }
        }
    }

    /// Puts a reply up, or behind its group's; `false` for one already there,
    /// since a server and its twin can both report one turn.
    pub fn add(&mut self, key: &str, bot: Option<&str>, title: &str, text: &str) -> bool {
        self.next += 1;
        let m = Message {
            id: self.next,
            key: key.into(),
            bot: bot.map(str::to_string),
            title: title.into(),
            text: text.into(),
            shown_at: None,
            offset: 0.,
            ease: None,
            leaving: None,
        };
        match self.queues.iter_mut().find(|q| q.first().is_some_and(|f| f.group() == m.group())) {
            Some(q) if q.last().is_some_and(|l| l.text == m.text) => return false,
            Some(q) => q.push(m),
            None => self.queues.push(vec![m]),
        }
        true
    }

    pub fn get(&self, id: u64) -> Option<&Message> {
        self.queues.iter().flatten().find(|m| m.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Message> {
        self.queues.iter_mut().flatten().find(|m| m.id == id)
    }

    pub fn clear(&mut self, id: u64) {
        for q in &mut self.queues {
            q.retain(|m| m.id != id);
        }
        self.queues.retain(|q| !q.is_empty());
        if self.press.is_some_and(|p| p.id == id) {
            self.press = None;
        }
    }

    pub fn clear_all(&mut self) {
        self.queues.clear();
        self.press = None;
        self.swipe = None;
    }

    /// Moves time on: shown bubbles start their clocks, one whose time is up
    /// fades out unless `speaking` holds it, and a faded one goes. Answers
    /// whether anything is still moving.
    pub fn tick(&mut self, speaking: impl Fn(&Message) -> bool) -> bool {
        let now = Instant::now();
        let ids: Vec<u64> = self.shown().iter().flat_map(|g| g.iter().map(|m| m.id)).collect();
        let pressed = self.press.map(|p| p.id);
        let swiping = self.swipe.map(|s| s.0);
        let mut gone = Vec::new();
        let mut moving = false;
        for m in self.queues.iter_mut().flatten() {
            if !ids.contains(&m.id) {
                continue;
            }
            let at = *m.shown_at.get_or_insert(now);
            if let Some(e) = m.ease {
                let (x, done) = e.now();
                if done {
                    m.offset = x;
                    m.ease = None;
                    // Thrown off the screen: gone at the end of its travel.
                    if x.abs() >= OFFSCREEN {
                        gone.push(m.id);
                    }
                } else {
                    moving = true;
                }
            }
            if let Some(left) = m.leaving {
                if left.elapsed() >= LEAVE {
                    gone.push(m.id);
                } else {
                    moving = true;
                }
            } else if at.elapsed() >= m.lasts() && Some(m.id) != pressed && Some(m.id) != swiping && !speaking(m) {
                // Never gone while it is still being read out.
                m.leaving = Some(now);
                moving = true;
            }
            moving |= at.elapsed() < ENTER;
        }
        for id in gone {
            self.clear(id);
        }
        moving
    }

    pub fn press(&mut self, id: u64, x: f32) {
        if let Some(m) = self.get_mut(id) {
            m.ease = None;
        }
        self.press = Some(Press { id, x, last_dx: 0. });
    }

    /// The pressed bubble follows the pointer.
    pub fn drag(&mut self, x: f32) {
        let Some(p) = self.press.as_mut() else { return };
        let (id, start) = (p.id, p.x);
        if let Some(m) = self.get_mut(id) {
            let dx = x - start;
            let step = dx - m.offset;
            m.offset = dx;
            if let Some(p) = self.press.as_mut() {
                p.last_dx = step;
            }
        }
    }

    /// The mouse let go: a press that barely moved is a click, answered with
    /// its message to open; anything else is thrown or settles back.
    pub fn up(&mut self) -> Option<Release> {
        let p = self.press.take()?;
        let m = self.get_mut(p.id)?;
        if m.offset.abs() < 4. {
            m.offset = 0.;
            let m = m.clone();
            self.clear(p.id);
            return Some(Release::Clicked(m));
        }
        self.release(p.id, p.last_dx * 8.)
    }

    /// A trackpad's sideways swipe over a bubble: it follows the fingers.
    pub fn swipe(&mut self, id: u64, dx: f32) {
        if self.swipe.is_some_and(|s| s.0 != id) {
            return;
        }
        if let Some(m) = self.get_mut(id) {
            m.ease = None;
            m.offset += dx;
        }
        self.swipe = Some((id, Instant::now(), dx));
    }

    /// A swipe that has rested or ended is let go, as a drag's release is.
    pub fn end_swipe(&mut self, force: bool) -> Option<Release> {
        let (id, at, last) = self.swipe?;
        if !force && at.elapsed() < Duration::from_millis(150) {
            return None;
        }
        self.swipe = None;
        self.release(id, last * 8.)
    }

    /// Let go: a flick or a long enough drag slides it off as it was heading,
    /// at the speed it was thrown; anything less settles back.
    fn release(&mut self, id: u64, flick: f32) -> Option<Release> {
        let m = self.get_mut(id)?;
        let end = m.offset + flick;
        if end.abs() <= THROW_AT {
            m.ease = Some(Ease { from: m.offset, to: 0., at: Instant::now(), took: Duration::from_millis(300) });
            return None;
        }
        let to = if end < 0. { -OFFSCREEN } else { OFFSCREEN };
        m.ease = Some(Ease { from: m.offset, to, at: Instant::now(), took: Duration::from_millis(320) });
        Some(Release::Thrown(m.clone()))
    }
}

pub enum Release {
    Clicked(Message),
    Thrown(Message),
}

/// Where the bubbles sit on the screen, in GPUI pixels: top right, across
/// 55–85% of the width, faces just left of that, from a fifth of the way down.
struct Layout {
    window: gpui::Bounds<gpui::Pixels>,
    left: f32,
    top: f32,
    width: f32,
}

fn layout(glass: bool, cx: &App) -> Layout {
    let screen = crate::screen_bounds(cx);
    let (sw, sh) = (screen.size.width.as_f32(), screen.size.height.as_f32());
    let top_edge = crate::work_top(cx).max(screen.top().as_f32());
    let width = (sw * 0.3).round();
    let face_left = sw * 0.55 - FACE - GUTTER;
    let top = (sh * 0.2 - (top_edge - screen.top().as_f32())).max(12.).round();
    // The screen's whole width, so a bubble swiped either way fades out before
    // any edge could cut it; without a compositor nothing is clear, so the
    // window holds the column alone.
    let (x, w, left) = if glass {
        (screen.left().as_f32(), sw, face_left)
    } else {
        (screen.left().as_f32() + face_left - 16., FACE + GUTTER + width + 32., 16.)
    };
    Layout { window: gpui::Bounds::new(point(px(x), px(top_edge)), gpui::size(px(w), px(sh * 0.6))), left, top, width }
}

/// The bubbles' window: up while there is a bubble, gone after the last.
pub fn sync(island: &Entity<Island>, cx: &mut App) {
    let (want, has) = {
        let i = island.read(cx);
        (!i.bubbles.is_empty(), i.bubbles_window.is_some())
    };
    if want && !has {
        let glass = crate::sys::compositing();
        let at = layout(glass, cx);
        let state = island.clone();
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(at.window)),
                titlebar: None,
                kind: WindowKind::PopUp,
                // Drawn, never focused: a reply must not take the keys from the app being typed in.
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: if glass { WindowBackgroundAppearance::Transparent } else { WindowBackgroundAppearance::Opaque },
                app_id: Some("dray-island".into()),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&state, |_, _, cx| cx.notify()).detach();
                    BubblesView { island: state, glass, motion: Default::default(), image: None, retired: Vec::new(), still: Default::default(), centres: Default::default(), rects: Default::default() }
                })
            },
        );
        let Ok(handle) = opened else { return };
        let wid = crate::wid_of(&handle, false, cx);
        if let Some(id) = wid {
            crate::sys::pass_mouse(id, true);
        }
        island.update(cx, |i, _| {
            i.bubbles_window = Some((handle, wid));
            i.bubbles_mouse = false;
        });
        tick(island, cx);
    } else if !want && has {
        if let Some((window, _)) = island.update(cx, |i, _| i.bubbles_window.take()) {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }
}

/// Every 50ms while bubbles are up: their clocks, and the mouse taken only
/// over a bubble.
fn tick(island: &Entity<Island>, cx: &mut App) {
    let island = island.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let up = cx.update(|cx| {
                let released = island.update(cx, |i, cx| {
                    let speaking = i.voice.as_ref().and_then(|v| v.speaking_bot().map(str::to_string));
                    let moving = i.bubbles.tick(|m| m.bot.is_some() && m.bot == speaking);
                    let released = i.bubbles.end_swipe(false);
                    if moving || released.is_some() {
                        cx.notify();
                    }
                    released
                });
                if let Some(r) = released {
                    crate::bubble_released(&island, r, cx);
                }
                hover(&island, cx);
                sync(&island, cx);
                island.read(cx).bubbles_window.is_some()
            });
            if !up {
                break;
            }
        }
    })
    .detach();
}

/// The window lets the mouse through but over a bubble, read off the pointer
/// as the Mac reads its mouse-moved events.
fn hover(island: &Entity<Island>, cx: &mut App) {
    let (wid, rects, taking, pressed) = {
        let i = island.read(cx);
        let Some((_, Some(wid))) = &i.bubbles_window else { return };
        (*wid, i.bubble_rects.clone(), i.bubbles_mouse, i.bubbles.press.is_some())
    };
    let scale = crate::scale(cx);
    let over = crate::sys::pointer().is_some_and(|(x, y)| {
        let (x, y) = (x as f32 / scale, y as f32 / scale);
        rects.iter().any(|r| r.contains(&point(px(x), px(y))))
    });
    // A drag keeps the mouse wherever it wanders until it lets go.
    let want = over || pressed;
    if want != taking {
        crate::sys::pass_mouse(wid, !want);
        island.update(cx, |i, _| i.bubbles_mouse = want);
    }
}

pub struct BubblesView {
    island: Entity<Island>,
    glass: bool,
    /// The talking face's own clock and its last frame, as the orb keeps them.
    motion: crate::orb::Motion,
    image: Option<(u64, std::sync::Arc<gpui::RenderImage>)>,
    retired: Vec<std::sync::Arc<gpui::RenderImage>>,
    /// Each bot's face at rest, rasterised here as the talking one is: `img`
    /// decodes off the frame, so a face handed back from talking went blank
    /// until it landed.
    still: std::collections::HashMap<(String, u32), std::sync::Arc<gpui::RenderImage>>,
    /// Where each group's first bubble centres, down from the top of its
    /// column, as last laid out: the face centres on it, as the Mac's does.
    centres: std::collections::HashMap<u64, f32>,
    /// Each group's bubbles on screen, by its first: the only places the
    /// window takes the mouse, so the room around a short one stays clickable.
    rects: std::collections::HashMap<u64, Vec<gpui::Bounds<gpui::Pixels>>>,
}

impl Render for BubblesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let at = layout(self.glass, cx);
        let (shown, speaking, bots) = {
            let island = self.island.read(cx);
            let shown: Vec<Vec<Message>> = island.bubbles.shown().into_iter().map(<[Message]>::to_vec).collect();
            (shown, island.voice.as_ref().and_then(|v| v.speaking_bot()).map(str::to_string), island.bots.clone())
        };
        let mut animating = false;
        let view = cx.entity();
        let firsts: Vec<u64> = shown.iter().map(|g| g[0].id).collect();
        self.centres.retain(|id, _| firsts.contains(id));
        self.rects.retain(|id, _| firsts.contains(id));
        let groups: Vec<AnyElement> = shown
            .iter()
            .map(|group| {
                let first = &group[0];
                let bot = first.bot.as_ref().and_then(|id| bots.iter().find(|b| &b.id == id)).cloned();
                let talking = bot.is_some() && first.bot == speaking;
                // A task no bot runs keeps the face's room empty, so its bubbles line up with the bots'.
                let face: AnyElement = match &bot {
                    Some(b) if talking => {
                        animating = true;
                        self.talking_face(b, cx).into_any_element()
                    }
                    Some(b) => self.still_face(b, cx).into_any_element(),
                    None => div().w(px(FACE)).flex_none().into_any_element(),
                };
                let title = first.bot.is_none().then(|| {
                    div()
                        .pl(px(4.))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::hsla(0., 0., 1., 0.75))
                        .truncate()
                        .child(first.title.clone())
                });
                let bubbles = group.iter().map(|m| {
                    animating |= m.ease.is_some() || m.leaving.is_some() || m.shown_at.is_none_or(|a| a.elapsed() < ENTER);
                    self.bubble(m, at.width)
                });
                // Until measured, a first bubble of one line: 8 + 20 + 8 tall.
                let key = first.id;
                let titled = title.is_some();
                let centre = self.centres.get(&key).copied().unwrap_or(18.);
                // Whichever is shorter moves down, so neither rises above the group.
                let lower = centre - FACE / 2.;
                let (view, island) = (view.clone(), self.island.clone());
                div()
                    .flex()
                    .items_start()
                    .gap(px(GUTTER))
                    .child(div().mt(px(lower.max(0.))).child(face))
                    .child(
                        div()
                            .on_children_prepainted(move |bounds, window, cx| {
                                let Some(top) = bounds.first().map(|b| b.top()) else { return };
                                let Some(b) = bounds.get(usize::from(titled)) else { return };
                                let centre = f32::from(b.center().y - top);
                                let origin = window.bounds().origin;
                                let mine = bounds[usize::from(titled)..].iter().map(|b| gpui::Bounds::new(b.origin + origin, b.size)).collect();
                                let all = view.update(cx, |this, cx| {
                                    if this.centres.insert(key, centre).is_none_or(|was| (was - centre).abs() > 0.5) {
                                        cx.notify();
                                    }
                                    this.rects.insert(key, mine);
                                    this.rects.values().flatten().copied().collect()
                                });
                                island.update(cx, |i, _| i.bubble_rects = all);
                            })
                            .mt(px((-lower).max(0.)))
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(4.))
                            .w(px(at.width))
                            .children(title)
                            .children(bubbles),
                    )
                    .into_any_element()
            })
            .collect();
        if animating {
            window.request_animation_frame();
        }
        let state = self.island.clone();
        let (moved, up) = (state.clone(), state.clone());
        div()
            .size_full()
            .when(!self.glass, |d| d.bg(rgb(0x000000)))
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    let x = e.position.x.as_f32();
                    moved.update(cx, |i, cx| {
                        i.bubbles.drag(x);
                        cx.notify();
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let up = up.clone();
                move |_: &MouseUpEvent, _, cx| let_go(&up, cx)
            })
            // A thrown bubble's drag can end past the window's edge.
            .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, _, cx| let_go(&up, cx))
            .child(
                div()
                    .absolute()
                    .left(px(at.left))
                    .top(px(at.top))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .children(groups),
            )
    }
}

fn let_go(island: &Entity<Island>, cx: &mut App) {
    let released = island.update(cx, |i, cx| {
        cx.notify();
        i.bubbles.up()
    });
    if let Some(r) = released {
        let island = island.clone();
        cx.defer(move |cx| crate::bubble_released(&island, r, cx));
    }
}

impl BubblesView {
    /// Drawn as the app's chat draws the reader's own message, in its dark blue.
    fn bubble(&self, m: &Message, width: f32) -> AnyElement {
        let (id, state, swiped) = (m.id, self.island.clone(), self.island.clone());
        div()
            .id(("bubble", id as usize))
            .relative()
            .left(px(m.offset()))
            .opacity(m.opacity())
            .max_w(px(width))
            .px(px(16.))
            .py(px(8.))
            .rounded(px(20.))
            .bg(rgb(BLUE))
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.3),
                offset: point(px(0.), px(4.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .text_size(px(15.))
            .line_height(px(20.))
            .text_color(gpui::white())
            .line_clamp(8)
            .child(crate::speech::bubble_text(&m.text))
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, cx| {
                let x = e.position.x.as_f32();
                state.update(cx, |i, cx| {
                    i.bubbles.press(id, x);
                    cx.notify();
                });
            })
            .on_scroll(move |e: &ScrollEvent, window, cx| {
                let dx = match e.delta {
                    gpui::ScrollDelta::Pixels(p) => p.x.as_f32(),
                    gpui::ScrollDelta::Lines(l) => l.x * 20.,
                };
                let ended = e.touch_phase == TouchPhase::Ended;
                if dx == 0. && !ended {
                    return;
                }
                let released = swiped.update(cx, |i, cx| {
                    // The fingers go the way the bubble does.
                    i.bubbles.swipe(id, -dx);
                    cx.notify();
                    if ended { i.bubbles.end_swipe(true) } else { None }
                });
                window.refresh();
                if let Some(r) = released {
                    let island = swiped.clone();
                    cx.defer(move |cx| crate::bubble_released(&island, r, cx));
                }
            })
            .into_any_element()
    }

    /// The bot's face moving with its voice, as the island's own face does while it listens.
    fn still_face(&self, bot: &crate::bots::Bot, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let face = bot.avatar.clone().unwrap_or_else(|| crate::bots::Avatar::seeded(&bot.id));
        let id = bot.id.clone();
        canvas(
            move |_, window, cx| {
                let pixels = (FACE * window.scale_factor()).round().max(1.) as u32;
                view.update(cx, |this, _| {
                    this.still
                        .entry((id, pixels))
                        .or_insert_with(|| {
                            let (bgra, side) = crate::bots::face_pixels(&face, pixels, crate::bots::Look::REST)
                                .unwrap_or_else(|| (vec![0; (pixels * pixels * 4) as usize], pixels));
                            let buffer = image::RgbaImage::from_raw(side, side, bgra).expect("a square of pixels");
                            std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(buffer)]))
                        })
                        .clone()
                })
            },
            |bounds, image, window, _| paint_face(bounds, image, window),
        )
        .size(px(FACE))
    }

    fn talking_face(&self, bot: &crate::bots::Bot, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let (prep, done) = (view.clone(), view);
        let face = bot.avatar.clone().unwrap_or_else(|| crate::bots::Avatar::seeded(&bot.id));
        canvas(
            move |_, window, cx| {
                let pixels = (FACE * window.scale_factor()).round().max(1.) as u32;
                prep.update(cx, |this, cx| {
                    let level = this.island.read(cx).voice.as_ref().map_or(0., |v| v.level());
                    let (frame, _) = this.motion.frame(FACE, Dictation::Recording, level);
                    let (bgra, side) = crate::bots::face_pixels(&face, pixels, crate::bots::Look::listening(&frame))
                        .unwrap_or_else(|| (vec![0; (pixels * pixels * 4) as usize], pixels));
                    let buffer = image::RgbaImage::from_raw(side, side, bgra).expect("a square of pixels");
                    let image = std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(buffer)]));
                    if let Some((_, old)) = this.image.replace((0, image.clone())) {
                        this.retired.push(old);
                    }
                    window.request_animation_frame();
                    image
                })
            },
            move |bounds, image, window, cx| {
                paint_face(bounds, image, window);
                for old in done.update(cx, |this, _| std::mem::take(&mut this.retired)) {
                    let _ = window.drop_image(old);
                }
            },
        )
        .size(px(FACE))
    }
}

/// A face rasterised with room to spare around it, centred on its box.
fn paint_face(bounds: gpui::Bounds<gpui::Pixels>, image: std::sync::Arc<gpui::RenderImage>, window: &mut Window) {
    let spare = (image.size(0).width.0 as f32 / window.scale_factor() - f32::from(bounds.size.width)).max(0.) / 2.;
    let bounds = bounds.dilate(px(spare));
    let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), image, 0, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Turn;

    fn add(b: &mut Bubbles, key: &str, bot: Option<&str>, text: &str) {
        assert!(b.add(key, bot, "Task", text));
    }

    #[test]
    fn three_a_bot_and_four_in_all() {
        let mut b = Bubbles::default();
        for n in 0..5 {
            add(&mut b, "a", Some("bot-a"), &format!("a{n}"));
        }
        add(&mut b, "b", Some("bot-b"), "b0");
        add(&mut b, "c", Some("bot-b"), "b1");
        let shown = b.shown();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].len(), 3);
        // A bot's own tasks sit under its face, in its group.
        assert_eq!(shown[1].iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["b0"]);
    }

    #[test]
    fn a_twin_report_is_one_bubble() {
        let mut b = Bubbles::default();
        add(&mut b, "a", None, "Done.");
        assert!(!b.add("a", None, "Task", "Done."));
    }

    #[test]
    fn lasts_its_reading_time() {
        assert_eq!(lasts("short"), Duration::from_secs(6));
        assert_eq!(lasts(&"word ".repeat(40)), Duration::from_secs(16));
        assert_eq!(lasts(&"word ".repeat(1000)), Duration::from_secs(60));
    }

    #[test]
    fn a_turn_ends_on_its_last_words_unless_dray_opened_it() {
        let mut b = Bubbles::default();
        assert_eq!(b.finished("s", &Turn::Prompt { kickoff: false, typed: true }), None);
        assert_eq!(b.finished("s", &Turn::Text("First.".into())), None);
        assert_eq!(b.finished("s", &Turn::Text("Last.".into())), None);
        assert_eq!(b.finished("s", &Turn::Ended { failed: false, final_text: None }).as_deref(), Some("Last."));
        b.finished("s", &Turn::Prompt { kickoff: true, typed: false });
        b.finished("s", &Turn::Text("Hello, I'm your bot.".into()));
        assert_eq!(b.finished("s", &Turn::Ended { failed: false, final_text: None }), None);
        b.finished("s", &Turn::Prompt { kickoff: false, typed: true });
        assert_eq!(b.finished("s", &Turn::Ended { failed: true, final_text: Some("Overloaded".into()) }), None);
        b.finished("s", &Turn::Prompt { kickoff: false, typed: true });
        assert_eq!(b.finished("s", &Turn::Ended { failed: false, final_text: Some("From the end.".into()) }).as_deref(), Some("From the end."));
    }

    #[test]
    fn a_click_opens_and_a_throw_goes() {
        let mut b = Bubbles::default();
        add(&mut b, "a", Some("bot"), "one");
        add(&mut b, "a", Some("bot"), "two");
        let one = b.shown()[0][0].id;
        b.press(one, 100.);
        b.drag(102.);
        assert!(matches!(b.up(), Some(Release::Clicked(m)) if m.text == "one"));
        let two = b.shown()[0][0].id;
        b.press(two, 100.);
        b.drag(130.);
        b.drag(160.);
        assert!(matches!(b.up(), Some(Release::Thrown(m)) if m.text == "two"));
        b.press(two, 0.);
        b.drag(10.);
        b.drag(12.);
        assert!(b.up().is_none());
    }
}
