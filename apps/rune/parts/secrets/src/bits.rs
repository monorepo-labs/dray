//! What the cards are built from: their shell, fields, buttons and marks.

use std::time::Duration;

use rune::{
    Color, Cursor, El, Icon, SecretInput, Shadow, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input,
};
use ui_base::faces::{Avatar, Mood, bot_face};
use ui_base::icons::{hero, lucide, machine_mark};
use ui_base::kit::{self, Button, FieldState, Look, Size, Variant};
use ui_base::{Action, App, fade, radius, type_};
use ui_vault::{passphrase_input, secret_field};
use url::{Position, Url};

use crate::state::State;

/// `text-sm`: 14px on a 20px line.
pub const SM: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// A small button's 12.8px label.
pub const LABEL: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(12.8, 500.0)
};

/// The card's own fill, whose fallback React names where it uses the token.
pub fn card_fill(look: &Look) -> Color {
    look.var_or("--permission-card", look.c.card)
}

/// A card's box: the form, `corner` round, its content `gap` apart. Paddings
/// are the CSS ones with the 1px border, which takes no room here.
pub fn shell(look: &Look, corner: f32, gap: f32, top: f32, bottom: f32) -> El {
    let edge = look.shadow("--shadow-raised-card");
    let lift = if edge.is_empty() {
        look.shadow("--shadow-card")
    } else {
        edge
    };
    kit::shadows(col(), lift)
        .w_full()
        .gap(gap)
        .px(16.0)
        .pt(top)
        .pb(bottom)
        .radius(corner)
        .border(1.0, look.var_or("--card-edge", look.c.border))
        .fill(card_fill(look))
}

/// The card with the line under it.
pub fn frame(card: El, foot: Option<El>) -> El {
    col()
        .w_full()
        .max_w(512.0)
        .self_start()
        .gap(8.0)
        .child(card)
        .children(foot)
}

/// What happens to the value, under the card.
pub fn foot(look: &Look, said: String) -> El {
    text(said)
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .wrap()
        .ml(15.0)
        .mr(15.0)
}

/// The mark, the title and, where there is one, the lock beside it.
pub fn title(look: &Look, mark: &'static Icon, said: &str, locked: bool) -> El {
    let c = &look.c;
    let lock = icon(&hero::LOCK_CLOSED, 16.0)
        .color(c.muted_foreground)
        .my(2.0)
        .label("Vault locked");
    row()
        .grow(1.0)
        .shrink()
        .items_start()
        .gap(6.0)
        .child(icon(mark, 16.0).color(c.foreground).my(2.0))
        .child(
            text(said.to_string())
                .font(type_::medium(SM))
                .color(c.foreground)
                .wrap_anywhere()
                .shrink(),
        )
        .children(locked.then_some(lock))
}

/// Why the agent asked, and the page the value comes from.
pub fn reason(look: &Look, key: &str, said: &str, url: Option<&str>) -> El {
    let c = &look.c;
    let why = text(said.to_string())
        .font(SM)
        .color(c.muted_foreground)
        .wrap()
        .max_w_full();
    let link = url.map(|url| {
        let at = openable(url);
        row()
            .key(format!("{key}/url"))
            .role("button")
            .focusable(true)
            .press_on_return()
            .items_center()
            .gap(4.0)
            .max_w_full()
            .hover_group()
            .cursor(Cursor::Pointer)
            .child(icon(&lucide::EXTERNAL_LINK, 12.0).color(c.foreground))
            .child(hover_line(&host_path(url), SM, c.foreground))
            // The system browser, never the session's: the agent can drive that one.
            .on_press(move |_: &mut App, tx: &mut Tx| {
                if let Err(e) = tx.open_url(&at) {
                    log::warn!("could not open a link: {e:?}");
                }
            })
    });
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gaps(0.0, 4.0)
        .child(why)
        .children(link)
}

/// Text underlined while the group round it is hovered.
fn hover_line(said: &str, font: TextStyle, ink: Color) -> El {
    let under = el().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0);
    row()
        .shrink()
        .child(text(said.to_string()).font(font).color(ink).truncate().shrink())
        .child(under.fill(ink).group_opacity(0.0, 1.0))
}

/// The card's cross.
pub fn decline(look: &Look, key: String, name: &str, disabled: bool, act: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let b = Button::new(key)
        .name(name)
        .icon(&lucide::X)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .disabled(disabled)
        .build(look)
        .radius(radius::LG)
        // Its 24px box rides the title's 20px line, centred on it.
        .my(-2.0)
        .help(name);
    pressed(b, disabled, act)
}

/// Wires a button's press, unless it can't be used now.
pub fn pressed(b: El, disabled: bool, act: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    if disabled { b } else { reachable(b).on_press(act) }
}

/// Lets the keys reach a pressable and Return press it, as a page's button.
pub fn reachable(b: El) -> El {
    b.focusable(true).press_on_return()
}

/// The card's main answer: the app's own button, small but 32px tall. It
/// keeps its full ink while it can't be used.
pub fn main_button(look: &Look, key: String, mark: &'static Icon, said: &str, disabled: bool) -> El {
    let ink = look.c.button_primary_foreground;
    Button::new(key)
        .name(said)
        .size(Size::Sm)
        .trailing(
            row()
                .items_center()
                .gap(4.0)
                .shrink()
                .child(icon(mark, 16.0).color(ink))
                .child(text(said.to_string()).font(LABEL).color(ink).truncate().shrink()),
        )
        .build(look)
        .h(32.0)
        .disabled(disabled)
}

/// Dims a card's button during a wait: its field may be filled, so only that
/// says it is off.
pub fn waiting(b: El, wait: u64) -> El {
    if wait > 0 { b.opacity(0.5) } else { b }
}

/// [`main_button`] where a disabled one goes pale.
pub fn use_button(look: &Look, key: String, mark: &'static Icon, said: &str, disabled: bool) -> El {
    let b = main_button(look, key, mark, said, disabled).shrink();
    if disabled { b.dim(0.5) } else { b }
}

/// A quiet button beside the main one.
pub fn quiet(look: &Look, key: String, said: &str, font: TextStyle, ink: Color, disabled: bool) -> El {
    let c = &look.c;
    Button::new(key)
        .name(said)
        .size(Size::Sm)
        .variant(Variant::Ghost)
        .trailing(text(said.to_string()).font(font).color(ink).group_color(c.foreground))
        .disabled(disabled)
        .build(look)
        .h(32.0)
}

/// Back to the saved one the paste field replaced.
pub fn back_arrow(look: &Look, key: String, name: &str, disabled: bool) -> El {
    Button::new(key)
        .name(name)
        .icon(&lucide::ARROW_LEFT)
        .variant(Variant::Ghost)
        .size(Size::Icon)
        .muted()
        .disabled(disabled)
        .build(look)
        .ml(-8.0)
}

/// `IconToggle`: a square button that lights green while it is on.
pub fn icon_toggle(look: &Look, key: String, mark: &'static Icon, tip: &str, on: bool, disabled: bool) -> El {
    let add = look.var("--accent-add");
    let ink = if on { add } else { look.c.muted_foreground };
    let b = Button::new(key)
        .name(tip)
        .size(Size::Icon)
        .variant(if on { Variant::Ghost } else { Variant::Outline })
        .trailing(icon(mark, 16.0).color(ink))
        .disabled(disabled)
        .build(look)
        .role("button")
        .checked(on)
        .help(tip);
    if on {
        b.fill(fade(add, 0.15)).hover_fill(fade(add, 0.25))
    } else {
        b
    }
}

/// A switch with its words, which turn it too. `keeps` stops it shrinking.
pub fn labelled_switch(
    look: &Look,
    key: String,
    said: &str,
    on: bool,
    disabled: bool,
    keeps: bool,
    set: impl Fn(&mut App, bool) + Clone + 'static,
) -> El {
    let toggle = {
        let set = set.clone();
        kit::switch(look, &key, said, on)
            .disabled(disabled)
            .pipe_if(disabled, |e| e.opacity(0.5))
            .pipe_if(!disabled, |e| {
                reachable(e).on_press(move |app: &mut App, _: &mut Tx| set(app, !on))
            })
    };
    let words = text(said.to_string()).font(SM).color(look.c.muted_foreground);
    let words = if keeps { words } else { words.truncate().shrink() };
    let words = words
        .key(format!("{key}/label"))
        .pipe_if(!disabled, |e| {
            e.on_press(move |app: &mut App, _: &mut Tx| set(app, !on))
                .focusable(false)
        })
        .a11y_hidden();
    let r = row().items_center().gap(8.0).child(toggle).child(words);
    if keeps { r } else { r.max_w_full().shrink() }
}

/// Chains a step only some of the time.
pub trait PipeIf: Sized {
    fn pipe_if(self, on: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if on { f(self) } else { self }
    }
}

impl PipeIf for El {}

/// A text field as `input.tsx` draws one.
pub struct Input<'a> {
    pub key: String,
    pub name: &'a str,
    pub placeholder: &'a str,
    pub edit: &'a TextEdit,
    pub masked: bool,
    pub busy: bool,
    pub invalid: bool,
    /// A glyph inside on the left.
    pub lead: Option<&'static Icon>,
    /// Room held on the right for what [`Input::build`]'s caller lays over it.
    pub right: f32,
    pub fill: Option<Color>,
}

impl<'a> Input<'a> {
    pub fn new(key: String, name: &'a str, edit: &'a TextEdit) -> Input<'a> {
        Input {
            key,
            name,
            placeholder: name,
            edit,
            masked: false,
            busy: false,
            invalid: false,
            lead: None,
            right: 10.0,
            fill: None,
        }
    }

    /// The field in a box as wide as it is given. `wire` binds the text to
    /// where it lives; `over` is laid on it. Every one takes a secret value.
    pub fn build(self, look: &Look, wire: impl FnOnce(El) -> El, over: Option<El>) -> El {
        let c = &look.c;
        let dark = look.dark;
        let red = fade(c.destructive, if dark { 0.5 } else { 1.0 });
        let red_ring = fade(c.destructive, if dark { 0.4 } else { 0.2 });
        let (edge, lit, ring) = if self.invalid {
            (red, red, red_ring)
        } else {
            (c.input, c.ring, fade(c.ring, 0.5))
        };
        let rest = if dark { fade(c.input, 0.3) } else { Color::TRANSPARENT };
        // The caller's own fill outranks a busy field's, but for dark's.
        let fill = match (self.busy, self.fill) {
            (true, None) => fade(c.input, if dark { 0.8 } else { 0.5 }),
            (_, fill) => fill.unwrap_or(rest),
        };
        // The border outside the field fades with it.
        let lit = if self.busy { fade(lit, lit.a * 0.5) } else { lit };
        let key = self.key.clone();
        let mut field = text_input(self.edit, SM)
            .key(self.key)
            .single_line()
            .placeholder(self.placeholder, c.muted_foreground)
            .label(self.name)
            .color(c.foreground)
            .w_full()
            .h(32.0)
            // A web field's border takes a pixel of its own.
            .pl(if self.lead.is_some() { 33.0 } else { 11.0 })
            .pr(self.right + 1.0)
            .py(6.0)
            .radius(radius::LG)
            .border(1.0, edge)
            .fill(fill)
            .focus_ring(3.0, 0.0, ring)
            .focus_ring_always();
        if self.invalid {
            field = field.box_shadow(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 0.0,
                spread: 3.0,
                color: red_ring,
                inset: false,
            });
        }
        field = wire(field);
        if self.masked {
            field = field.secure();
        }
        field = secret_field(&key, kit::busy_field(field, self.busy));
        if self.busy {
            field = field.opacity(0.5);
        }
        let lead = self.lead.map(|i| {
            icon(i, 14.0)
                .color(c.muted_foreground)
                .pin(Some(10.0), Some(9.0), None, None)
        });
        el().grow(1.0)
            .shrink()
            .flex_basis(0.0)
            // `focus_border` is for the keyboard alone; a web field's shows on a click too.
            .radius(radius::LG)
            .focus_within_ring(1.0, -1.0, lit)
            .child(field)
            .children(lead)
            .children(over)
    }
}

/// A passphrase field with its padlock, reddened and marked where what was
/// typed was wrong. `said` is its name, then its placeholder.
pub fn passphrase(
    look: &Look,
    key: &str,
    said: [&str; 2],
    edit: &SecretInput,
    wrong: bool,
    busy: bool,
    wire: impl FnOnce(El) -> El,
) -> El {
    let c = &look.c;
    let state = FieldState {
        invalid: wrong,
        busy,
        ..FieldState::default()
    };
    let field = passphrase_input(look, key, edit, said[1], state, |e| wire(e.label(said[0])));
    let lock = icon(&hero::LOCK_CLOSED, 14.0).color(c.muted_foreground);
    let mark = wrong.then(|| icon(&hero::EXCLAMATION_CIRCLE, 16.0).color(c.destructive));
    el().grow(1.0)
        .shrink()
        .flex_basis(0.0)
        .child(field.w_full().pl(33.0).pr(if wrong { 33.0 } else { 11.0 }))
        .child(lock.pin(Some(10.0), Some(9.0), None, None))
        .children(mark.map(|m| m.pin(None, Some(8.0), Some(10.0), None)))
}

/// What went wrong, in the card.
pub fn error(look: &Look, said: &str) -> El {
    text(said.to_string())
        .font(type_::UI)
        .color(look.c.destructive)
        .wrap_anywhere()
        .role("alert")
}

/// `SavedPick`'s shape: a field's, holding what is sent in place of one typed.
/// `wraps` for a secret's name: cut short, it could hide the `_PROD` that tells
/// it from another.
pub fn field_shaped(look: &Look, key: String, mark: &'static Icon, said: &str, many: bool, wraps: bool) -> El {
    let c = &look.c;
    let words = text(said.to_string()).font(SM).color(c.foreground).grow(1.0).shrink();
    let words = if wraps {
        words.wrap_anywhere().flex_basis(0.0)
    } else {
        words.truncate()
    };
    let e = row()
        .key(key)
        .shrink()
        .min_h(32.0)
        // The border's 1 with each.
        .px(11.0)
        .py(5.0)
        .items_center()
        .gap(6.0)
        .radius(radius::LG)
        .border(1.0, c.input)
        .fill(if look.dark {
            fade(c.input, 0.3)
        } else {
            Color::TRANSPARENT
        })
        .child(icon(mark, 16.0).color(c.foreground).shrink_by(0.0))
        .child(words)
        .children(many.then(|| {
            icon(&lucide::CHEVRON_DOWN, 16.0)
                .color(c.muted_foreground)
                .shrink_by(0.0)
        }));
    kit::focus_ring(look, e.focus_border(c.ring))
}

/// The saved one a card sends, with a ⌄ where there is another to pick.
pub fn saved_pick(look: &Look, key: String, pick: &str, many: bool) -> El {
    let said = format!("Use saved {pick}");
    let name = if many {
        format!("{said}, or pick another")
    } else {
        said.clone()
    };
    field_shaped(look, key, &hero::KEY, &said, many, true).label(name)
}

/// Who a card or line names: a task by its session id, or a bot with its own
/// face. `machine` is set for a task on another machine.
pub struct Party {
    pub id: String,
    pub title: String,
    pub avatar: Avatar,
    pub machine: Option<String>,
}

impl Party {
    pub fn task(task: &ui_base::dray_core::events::SecretTask) -> Party {
        Party {
            id: task.session_id.clone(),
            title: task.title.clone(),
            avatar: Avatar::seeded(&task.session_id),
            machine: Some(task.machine.clone()).filter(|m| !m.is_empty()),
        }
    }

    pub fn face(&self, look: &Look, size: f32) -> El {
        bot_face(look, &self.avatar, size, Mood::Idle)
    }
}

/// The bot whose chat `session` is part of, or descends from.
pub fn bot_of(app: &App, session: &str) -> Option<Party> {
    let mut at = app.store.session(session);
    for _ in 0..8 {
        let item = at?;
        if let Some(bot) = app.store.bot_at(&item.cwd) {
            let own = bot.avatar.as_ref().map(|a| Avatar {
                shape: a.shape.clone(),
                hue: a.hue as f32,
                colour: a.colour.clone(),
            });
            return Some(Party {
                id: bot.id.clone(),
                title: bot.name.clone(),
                avatar: own.unwrap_or_else(|| Avatar::seeded(&bot.id)),
                machine: None,
            });
        }
        // A settled or deleted parent is not held: the adoption bridges it.
        let up = |id: &Option<String>| id.as_ref().and_then(|id| app.store.session(id));
        at = up(&item.parent_session_id).or_else(|| up(&item.adopted_by));
    }
    None
}

/// Opens a party's chat: a task beside the bot's chat being read, or in its
/// place on ⌘-click.
pub fn open_party(app: &mut App, id: &str, tx: &mut Tx) {
    let action = to_party(app, id.into(), tx.mods().cmd);
    app.act(action, tx);
}

fn to_party(app: &App, id: String, alone: bool) -> Action {
    if app.store.bots.iter().any(|b| b.id == id) {
        return Action::OpenBot(id);
    }
    let read = app.nav.session.as_deref().and_then(|s| app.store.session(s));
    match read.and_then(|i| app.store.bot_at(&i.cwd)) {
        Some(_) => Action::OpenTask { id, alone },
        None => Action::Open(id),
    }
}

/// The task that asked, on a bot's card: its face, title and machine.
pub fn asker(look: &Look, key: String, party: &Party, face: El) -> El {
    let c = &look.c;
    let id = party.id.clone();
    row()
        .key(key)
        .role("button")
        .label(party.title.clone())
        .focusable(true)
        .press_on_return()
        .items_center()
        .gap(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .child(face)
        .child(
            text(party.title.clone())
                .font(SM)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .truncate()
                .shrink(),
        )
        .children(party.machine.as_deref().and_then(|m| machine_mark(look, m)))
        .on_press(move |app: &mut App, tx: &mut Tx| open_party(app, &id, tx))
}

/// The tile a card's rows sit on, 4px in from its edge, and the line between
/// two of them, which is the card's own fill.
pub fn tile(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    let split = card_fill(look);
    let mut tile = col().mx(-12.0).radius(16.0).fill(look.var("--veil-raised"));
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            tile = tile.child(el().h(1.0).fill(split));
        }
        tile = tile.child(r);
    }
    tile
}

/// `hostOf` for a secret's page: `github.com/settings/tokens`.
pub fn host_path(url: &str) -> String {
    host_of(url).map_or_else(
        || url.into(),
        |(host, path)| if path == "/" { host } else { host + &path },
    )
}

/// `hostOf` for a sign-in's button: `github.com` for `github.com/login/device`.
pub fn host(url: &str) -> String {
    host_of(url).map_or_else(
        || url.into(),
        |(host, _)| host.strip_prefix("www.").map_or(host.clone(), String::from),
    )
}

/// A web address's `host` and `pathname`, as the browser's `URL` reads them: a
/// host spelled in look-alike letters shows its `xn--` name.
fn host_of(url: &str) -> Option<(String, String)> {
    let url = Url::parse(url).ok()?;
    let host = &url[Position::BeforeHost..Position::AfterPort];
    Some((host.into(), url.path().into()))
}

/// `url` as Rune will open it: it refuses a few characters browsers let through,
/// like the brackets of `?scopes[]=repo`.
pub fn openable(url: &str) -> String {
    let Ok(parsed) = Url::parse(url) else { return url.into() };
    let mut out = parsed[..Position::BeforePath].to_string();
    for c in parsed[Position::BeforePath..].chars() {
        match c {
            '[' | ']' | '{' | '}' | '|' | '^' | '`' | '\\' => out += &format!("%{:02X}", c as u32),
            _ => out.push(c),
        }
    }
    out
}

/// Runs `then` in a while. Never in a snapshot, whose clock stands still.
#[cfg(not(test))]
pub fn after(app: &App, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(then);
    });
}

#[cfg(test)]
pub use clock::after;

/// A clock the tests move by hand.
#[cfg(test)]
pub mod clock {
    use std::cell::RefCell;

    use super::{App, Duration, Tx};

    type Then = Box<dyn FnOnce(&mut App, &mut Tx)>;
    type Due = (Duration, Then);

    thread_local!(static SET: RefCell<Vec<Due>> = const { RefCell::new(Vec::new()) });

    /// Holds `then` until [`pass`] has moved past `wait`.
    pub fn after(_: &App, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        SET.with_borrow_mut(|set| set.push((wait, Box::new(then))));
    }

    /// Lets `by` pass and answers what came due, in the order it was set.
    pub fn pass(by: Duration) -> Vec<Then> {
        SET.with_borrow_mut(|set| {
            let (due, left) = std::mem::take(set).into_iter().partition(|(wait, _)| *wait <= by);
            *set = left;
            set.iter_mut().for_each(|(wait, _)| *wait -= by);
            due.into_iter().map(|(_, then): Due| then).collect()
        })
    }
}

/// What the open cards hold. The part makes it at launch.
pub fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_reads_as_its_host_and_page() {
        assert_eq!(
            host_path("https://github.com/settings/tokens"),
            "github.com/settings/tokens"
        );
        assert_eq!(host_path("https://github.com/"), "github.com");
        assert_eq!(host_path("https://GitHub.com:443?tab=1"), "github.com");
        assert_eq!(host_path("http://localhost:3000/x#y"), "localhost:3000/x");
        assert_eq!(host_path("not a link"), "not a link");
        assert_eq!(host_path("https://a:b@github.com/x"), "github.com/x");
    }

    #[test]
    fn a_sign_in_reads_as_its_host_alone() {
        assert_eq!(host("https://www.github.com/login/device"), "github.com");
        assert_eq!(host("https://claude.ai/oauth?x=1"), "claude.ai");
        assert_eq!(host("nope"), "nope");
    }

    #[test]
    fn a_host_in_look_alike_letters_is_given_away() {
        // The second letter is a Cyrillic one.
        assert_eq!(host("https://g\u{456}thub.com/login"), "xn--gthub-n2e.com");
    }

    #[test]
    fn a_link_keeps_its_meaning_and_opens() {
        assert_eq!(
            openable("https://example.com/new?scopes[]=repo|x"),
            "https://example.com/new?scopes%5B%5D=repo%7Cx"
        );
        assert_eq!(openable("http://[::1]:3000/a%20b#c"), "http://[::1]:3000/a%20b#c");
        assert_eq!(openable("nope"), "nope");
    }

    #[test]
    fn from_a_bots_chat_a_task_opens_beside_it_or_alone() {
        let mut app = App::with_parts(&[]);
        ui_base::fixture::world(&mut app);
        let mut opens = |read: &str, id: &str, alone| {
            app.nav.session = Some(read.into());
            to_party(&app, id.into(), alone)
        };
        assert!(matches!(
            opens("bot-chat", "idle", false),
            Action::OpenTask { alone: false, .. }
        ));
        assert!(matches!(
            opens("bot-chat", "idle", true),
            Action::OpenTask { alone: true, .. }
        ));
        assert!(matches!(opens("site", "idle", true), Action::Open(id) if id == "idle"));
        assert!(matches!(opens("site", "bot", false), Action::OpenBot(id) if id == "bot"));
    }
}
