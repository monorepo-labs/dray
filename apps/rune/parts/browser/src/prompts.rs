//! What a page asks of the reader: its `alert`, `confirm` and `prompt`, whether
//! to leave it, a site's password, and the camera and its like.
//!
//! Chromium draws these itself in the React app. This engine draws none, so they
//! are Dray's own dialog over the page alone: the other tabs stay in reach.

use std::collections::BTreeMap;

use rune::{Align, Color, Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Transition, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{ANIMATE, Button, Input, SHADOW_LG, SHADOW_MD, Size, Variant, focus_ring, popover_surface, shadows};
use ui_base::theme::Theme;
use ui_base::{App, fade, radius, type_};
use ui_pages::browser_pane::BrowserHost;
use ui_pages::browser_pane::prompts::{DialogGate, PermissionDecision, TabPromptState};
pub use ui_pages::browser_pane::{DialogKind, PermissionKind};

use crate::address::host_of;
use crate::calls::web;
use crate::engine;
use crate::web::Web;

/// One question, as the engine words it.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// `repeat` is one that came straight after another, which the page can be stopped from.
    Dialog {
        kind: DialogKind,
        origin: String,
        message: String,
        given: String,
        repeat: bool,
    },
    /// `again` is one asked anew because the last answer was refused.
    Password {
        host: String,
        realm: String,
        again: bool,
    },
    Permission {
        origin: String,
        kinds: Vec<PermissionKind>,
    },
}

impl Ask {
    /// Whether it is "Leave site?".
    pub fn leaves(&self) -> bool {
        matches!(
            self,
            Ask::Dialog {
                kind: DialogKind::Leave,
                ..
            }
        )
    }
}

/// The question a page waits on. Any behind it come after.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub id: u64,
    pub ask: Ask,
    /// It has been up long enough to be read, so a press meant for the page
    /// under it no longer lands on an answer.
    pub live: bool,
}

/// What a reader has put in so far.
#[derive(Default)]
pub struct Form {
    pub text: TextEdit,
    pub user: TextEdit,
    pub password: TextEdit,
    pub stop: bool,
}

/// A question on screen, with what is typed in it.
pub struct Open {
    pub asked: Asked,
    pub form: Form,
}

/// Every page's question, by its tab.
pub type Prompts = BTreeMap<i64, Open>;

/// The question at the front of what a page asks.
pub fn of(page: &TabPromptState) -> Option<Asked> {
    if let DialogGate::Open { dialog, repeat, .. } = &page.dialog {
        let ask = Ask::Dialog {
            kind: dialog.kind,
            origin: dialog.origin.clone(),
            message: dialog.message.clone(),
            given: dialog.default_text.clone(),
            repeat: *repeat && dialog.kind != DialogKind::Leave,
        };
        return Some(Asked {
            id: dialog.id,
            ask,
            live: page.dialog.armed(),
        });
    }
    if let Some(auth) = page.auth.active() {
        let c = &auth.challenge;
        let usual = matches!((c.origin.starts_with("https:"), c.port), (true, 443) | (false, 80));
        let ask = Ask::Password {
            host: if usual {
                c.host.clone()
            } else {
                format!("{}:{}", c.host, c.port)
            },
            realm: c.realm.clone(),
            again: auth.attempt > 1,
        };
        return Some(Asked {
            id: c.id,
            ask,
            live: page.auth.armed(),
        });
    }
    let asked = &page.permission.active()?.request;
    Some(Asked {
        id: asked.id,
        ask: Ask::Permission {
            origin: asked.origin.clone(),
            kinds: asked.kinds.clone(),
        },
        live: page.permission.armed(),
    })
}

/// Takes in what every page asks now. Answers whether any of it is new.
pub fn told(app: &mut App, asked: BTreeMap<i64, Asked>, tx: &mut Tx) -> bool {
    let was = std::mem::take(&mut web(app).prompts);
    let same = was.len() == asked.len() && was.iter().all(|(tab, o)| asked.get(tab) == Some(&o.asked));
    if same {
        web(app).prompts = was;
        return false;
    }
    let mut was = was;
    let mut came = Vec::new();
    for (tab, asked) in asked {
        let old = was.remove(&tab);
        let form = old.filter(|o| o.asked.id == asked.id && kin(&o.asked.ask, &asked.ask));
        let form = form.map(|o| o.form).unwrap_or_else(|| {
            came.push(tab);
            Form {
                text: match &asked.ask {
                    Ask::Dialog { given, .. } => TextEdit::new(given),
                    _ => TextEdit::default(),
                },
                ..Form::default()
            }
        });
        web(app).prompts.insert(tab, Open { asked, form });
    }
    settle(app);
    for tab in came {
        if engine::shows(app, tab) && may_take_keys(app, tab, tx) {
            focus(app, tab, tx);
        }
    }
    true
}

/// Whether a question may take the keyboard: from its own page and toolbar, and
/// never from what is being typed, an address included.
fn may_take_keys(app: &App, tab: i64, tx: &Tx) -> bool {
    let typing = app.part::<Web>().is_some_and(|w| w.fields.values().any(|f| f.focused));
    let ours = |pane: &str| tx.focus_within(pane);
    tx.focused().is_none() || !typing && (ours("browser/main") || ours(&format!("browser/{tab}")))
}

/// The ids of the three kinds are counted apart.
fn kin(a: &Ask, b: &Ask) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// Turns down what a page wants while an agent's verb runs: a permission or a
/// password, which the agent can't see. Its `alert`, `confirm`, `prompt` and
/// "Leave site?" are the reader's to answer, in a browser signed in as them; the
/// verb fails by its own limit meanwhile. And turns down a page that wants to
/// notify: the React app never asks for one, and nobody would see its notices.
pub fn settle(app: &mut App) {
    let w = web(app);
    let refused = |(tab, open): (&i64, &Open)| {
        let ask = &open.asked.ask;
        let agents = w.driving(*tab) && !matches!(ask, Ask::Dialog { .. });
        (agents || notifies(ask)).then_some(*tab)
    };
    let tabs: Vec<i64> = w.prompts.iter().filter_map(refused).collect();
    for tab in tabs {
        answer(app, tab, false, None);
    }
}

fn notifies(ask: &Ask) -> bool {
    matches!(ask, Ask::Permission { kinds, .. } if kinds[..] == [PermissionKind::Notifications])
}

/// Whether the keyboard is in this tab's question.
pub fn holds(tab: i64, tx: &Tx) -> bool {
    tx.focus_within(&key(tab, "card"))
}

/// Puts the keyboard where the question is answered. A permission has none: the
/// page goes on under it.
pub fn focus(app: &App, tab: i64, tx: &mut Tx) -> bool {
    let Some(open) = app.part::<Web>().and_then(|w| w.prompts.get(&tab)) else {
        return false;
    };
    let part = match &open.asked.ask {
        Ask::Dialog { kind, .. } => match kind {
            DialogKind::Prompt => "text/text",
            _ => "yes",
        },
        Ask::Password { .. } => "user/text",
        Ask::Permission { .. } => return false,
    };
    tx.focus_when_shown(key(tab, part), false);
    true
}

fn key(tab: i64, part: &str) -> String {
    format!("ask/{tab}/{part}")
}

/// The reader's own answer, which waits until the question could have been read.
fn answered(app: &mut App, tab: i64, yes: bool, tx: &Tx) {
    if web(app).prompts.get(&tab).is_some_and(|o| o.asked.live) {
        answer(app, tab, yes, Some(tx));
    }
}

fn answer(app: &mut App, tab: i64, yes: bool, tx: Option<&Tx>) {
    let Some(Open { asked, mut form }) = web(app).prompts.remove(&tab) else {
        return;
    };
    let id = asked.id;
    let leaves = asked.ask.leaves();
    let mut typed = |of: fn(&mut Form) -> &mut TextEdit| std::mem::take(&mut of(&mut form).text);
    let (text, user, password) = (
        typed(|f| &mut f.text),
        typed(|f| &mut f.user),
        typed(|f| &mut f.password),
    );
    let say = move |host: &mut BrowserHost, page| match asked.ask {
        Ask::Dialog { .. } => host.answer_dialog(page, id, yes, text, form.stop),
        Ask::Password { .. } => host.answer_auth(page, id, yes.then_some((user, password))),
        // For as long as the site is visited: there is nowhere yet to take a longer one back.
        Ask::Permission { .. } => {
            let said = if yes {
                PermissionDecision::AllowOnce
            } else {
                PermissionDecision::Dismiss
            };
            host.answer_permission(page, id, said)
        }
    };
    engine::reply(app, tab, say, tx);
    match (leaves, yes) {
        (true, true) => engine::leave(app, tab),
        (true, false) => engine::keep(app, tab),
        _ => {}
    }
}

fn block(app: &mut App, tab: i64, tx: &Tx) {
    if let Some(open) = web(app).prompts.get(&tab).filter(|o| o.asked.live) {
        let id = open.asked.id;
        web(app).prompts.remove(&tab);
        let say = move |host: &mut BrowserHost, page| host.answer_permission(page, id, PermissionDecision::BlockOnce);
        engine::reply(app, tab, say, Some(tx));
    }
}

/// A tab's question, over its page.
pub fn over(app: &App, tab: i64) -> Option<El> {
    let look = app.look();
    let open = app.part::<Web>()?.prompts.get(&tab)?;
    Some(match &open.asked.ask {
        Ask::Dialog {
            kind,
            origin,
            message,
            repeat,
            ..
        } => dialog(look, tab, &open.form, *kind, origin, message, *repeat),
        Ask::Password { host, realm, again } => password(look, tab, &open.form, host, realm, *again),
        Ask::Permission { origin, kinds } => permission(look, tab, origin, kinds),
    })
}

/// The site a dialog is from. A page of no site, as `about:blank`, has no name.
fn site(origin: &str) -> Option<String> {
    origin.contains("://").then(|| host_of(origin))
}

fn dialog(look: &Theme, tab: i64, form: &Form, kind: DialogKind, origin: &str, message: &str, repeat: bool) -> El {
    let who = site(origin);
    let (title, message, yes) = match kind {
        DialogKind::Leave => (
            "Leave site?".into(),
            "Changes you made may not be saved.".into(),
            "Leave",
        ),
        _ => {
            let title = who
                .as_ref()
                .map_or("This page says".into(), |who| format!("{who} says"));
            (title, message.to_string(), "OK")
        }
    };
    let words = (!message.is_empty()).then(|| {
        let words = text(message.clone())
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .selectable(true)
            .wrap();
        col()
            .key(key(tab, "words"))
            .max_h(160.0)
            .scroll(ScrollSpec::default())
            .child(words)
    });
    let input = (kind == DialogKind::Prompt).then(|| {
        Input::new(key(tab, "text"), &form.text, "")
            .name(if message.is_empty() { title.clone() } else { message })
            .font(type_::UI)
            .build(look, |e| typed(e, tab, |form| &mut form.text).select_all_on_focus(true))
    });
    let stop = repeat.then(|| {
        let who = who.unwrap_or_else(|| "this page".into());
        stop(look, tab, form.stop, format!("Don't allow {who} to prompt you again"))
    });
    let no = (kind != DialogKind::Alert).then_some("Cancel");
    modal(look, tab, &title, words.into_iter().chain(input).chain(stop), no, yes)
}

fn password(look: &Theme, tab: i64, form: &Form, host: &str, realm: &str, again: bool) -> El {
    let line = |words: String, ink: Color| text(words).font(type_::UI).color(ink).selectable(true).wrap();
    let why = again.then(|| line("That username or password was not accepted.".into(), look.c.destructive));
    let said = (!realm.is_empty()).then(|| line(format!("The site says: “{realm}”"), look.c.muted_foreground));
    let user = Input::new(key(tab, "user"), &form.user, "Username")
        .font(type_::UI)
        .invalid(again)
        .build(look, |e| typed(e, tab, |form| &mut form.user));
    let secret = Input::new(key(tab, "password"), &form.password, "Password")
        .font(type_::UI)
        .invalid(again)
        .secure()
        .build(look, |e| typed(e, tab, |form| &mut form.password));
    let fields = col().gap(8.0).child(user).child(secret);
    let body = said.into_iter().chain(why).chain([fields]);
    modal(
        look,
        tab,
        &format!("Sign in to {host}"),
        body,
        Some("Cancel"),
        "Sign in",
    )
}

/// A field of a question: Enter answers it and Escape turns it down.
fn typed(field: El, tab: i64, of: impl Fn(&mut Form) -> &mut TextEdit + 'static) -> El {
    field
        .on_edit(move |app: &mut App| {
            let web = web(app);
            match web.prompts.get_mut(&tab) {
                Some(open) => of(&mut open.form),
                None => &mut web.nowhere,
            }
        })
        .on_submit(move |app: &mut App, tx| answered(app, tab, true, tx))
}

fn stop(look: &Theme, tab: i64, on: bool, words: String) -> El {
    let c = &look.c;
    let tick = row().size(14.0, 14.0).center().radius(radius::SM);
    let tick = if on {
        tick.fill(c.primary).child(
            icon(&lucide::CHECK, 10.0)
                .icon_stroke_scale(1.5)
                .color(c.primary_foreground),
        )
    } else {
        tick.border(1.0, fade(c.muted_foreground, 0.5))
            .group_border(c.muted_foreground)
    };
    let row = row()
        .key(key(tab, "stop"))
        .role("checkbox")
        .label(words.clone())
        .checked(on)
        .self_start()
        .gap(8.0)
        .items_center()
        .radius(radius::SM)
        .hover_group()
        .cursor(Cursor::Pointer)
        .child(tick)
        .child(text(words).font(type_::UI).color(c.muted_foreground).wrap().shrink())
        .on_press(move |app: &mut App| {
            if let Some(open) = web(app).prompts.get_mut(&tab) {
                open.form.stop = !open.form.stop;
            }
        });
    focus_ring(look, row)
}

/// `ui_kit::Dialog`'s card over the one page, where that would cover the window.
fn modal(look: &Theme, tab: i64, title: &str, body: impl IntoIterator<Item = El>, no: Option<&str>, yes: &str) -> El {
    let c = &look.c;
    let head = text(title)
        .font(type_::medium(type_::UI))
        .color(look.var("--popover-foreground"))
        .selectable(true)
        .wrap();
    let button = |part: &str, button: Button, said: bool| {
        button
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| answered(app, tab, said, tx))
            .key(key(tab, part))
    };
    let no = no.map(|label| button("no", Button::cancel(key(tab, "no"), label), false));
    let yes = button("yes", Button::action(key(tab, "yes"), yes), true);
    let card = shadows(col(), SHADOW_LG)
        .key(key(tab, "card"))
        .role("alertdialog")
        .label(title)
        .w_full()
        .max_w(400.0)
        .max_h_full()
        .padding(20.0)
        .gap(16.0)
        .radius(radius::XL)
        .border(1.0, c.border)
        .border_layout()
        .child(head)
        .children(body)
        .child(row().gap(8.0).justify_end().children(no).child(yes));
    let card = popover_surface(look, card)
        .on_press(|_: &mut App, _: &mut Tx| {})
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| keys(app, tab, key, tx))
        .transition(Transition::scale(0.95).springs(ANIMATE));
    let card = ui_base::kit::moves(card);
    let scrim = el()
        .key(key(tab, "scrim"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden()
        .fill(Color::BLACK.alpha(0.5))
        // Or the press goes on to the page.
        .on_press(move |app: &mut App, tx: &mut Tx| {
            focus(app, tab, tx);
        });
    col()
        .key(key(tab, "over"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(16.0)
        .center()
        .child(scrim.instant_changes())
        .child(card)
        // An answer takes this whole box away, so it is what fades.
        .animated_changes()
        .transition(Transition::opacity().springs(ANIMATE))
}

fn keys(app: &mut App, tab: i64, key_: &KeyEvent, tx: &mut Tx) -> bool {
    match key_.key {
        Key::Escape => {
            answered(app, tab, false, tx);
            true
        }
        Key::Tab if !key_.mods.ctrl && !key_.mods.cmd && !key_.mods.alt => {
            let Some(open) = web(app).prompts.get(&tab) else {
                return false;
            };
            let order = stops(&open.asked.ask);
            let at = order
                .iter()
                .position(|part| tx.focused() == Some(key(tab, part).as_str()));
            let step = if key_.mods.shift { order.len() - 1 } else { 1 };
            let next = at.map_or(0, |at| (at + step) % order.len());
            tx.focus(key(tab, order[next]), true);
            true
        }
        _ => false,
    }
}

/// What Tab goes round in a question, so it never leaves one for the page.
fn stops(ask: &Ask) -> Vec<&'static str> {
    match ask {
        Ask::Dialog { kind, repeat, .. } => {
            let text = (*kind == DialogKind::Prompt).then_some("text/text");
            let stop = repeat.then_some("stop");
            let no = (*kind != DialogKind::Alert).then_some("no");
            text.into_iter().chain(stop).chain(no).chain(["yes"]).collect()
        }
        Ask::Password { .. } => vec!["user/text", "password/text", "no", "yes"],
        Ask::Permission { .. } => Vec::new(),
    }
}

fn wants(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Camera => "use your camera",
        PermissionKind::Microphone => "use your microphone",
        PermissionKind::Location => "know your location",
        PermissionKind::Notifications => "show notifications",
        PermissionKind::ClipboardRead => "see text and images copied to the clipboard",
    }
}

fn sentence(origin: &str, kinds: &[PermissionKind]) -> String {
    let who = site(origin).unwrap_or_else(|| "This page".into());
    let what = if kinds.contains(&PermissionKind::Camera) && kinds.contains(&PermissionKind::Microphone) {
        "use your camera and microphone".into()
    } else {
        kinds.iter().map(|k| wants(*k)).collect::<Vec<_>>().join(" and ")
    };
    format!("{who} wants to {what}")
}

/// Under the toolbar, with the page still in use behind it.
fn permission(look: &Theme, tab: i64, origin: &str, kinds: &[PermissionKind]) -> El {
    let c = &look.c;
    let words = sentence(origin, kinds);
    let button = |part: &str, label: &str, variant: Variant| {
        Button::new(key(tab, part))
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
            .build(look)
    };
    let close = Button::new(key(tab, "later"))
        .name("Not now")
        .icon(&lucide::X)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| answered(app, tab, false, tx));
    let said = text(words.clone())
        .font(type_::UI)
        .color(look.var("--popover-foreground"))
        .align(Align::Start)
        .wrap()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let card = shadows(row(), SHADOW_MD)
        .key(key(tab, "card"))
        .role("alertdialog")
        .label(words)
        .w_full()
        .max_w(480.0)
        .pl(14.0)
        .pr(8.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::XL)
        .border(1.0, c.border)
        .border_layout()
        .child(said)
        .child(
            button("block", "Block", Variant::Outline).on_press(move |app: &mut App, tx: &mut Tx| block(app, tab, tx)),
        )
        .child(
            button("allow", "Allow", Variant::Default)
                .on_press(move |app: &mut App, tx: &mut Tx| answered(app, tab, true, tx)),
        )
        .child(close);
    let card = popover_surface(look, card)
        .on_press(|_: &mut App, _: &mut Tx| {})
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let out = key.key == Key::Escape;
            if out {
                answered(app, tab, false, tx);
            }
            out
        })
        .transition(Transition::opacity().springs(ANIMATE));
    let card = ui_base::kit::moves(card);
    row()
        .key(key(tab, "over"))
        .pin(Some(8.0), Some(8.0), Some(8.0), None)
        .justify_center()
        .child(card.transition(Transition::none()))
        // An answer takes this whole box away, so it is what fades.
        .animated_changes()
        .transition(Transition::opacity().springs(ANIMATE))
}

#[cfg(test)]
mod tests {
    use rune::time::Instant;
    use serde_json::json;
    use ui_base::Part;
    use ui_pages::browser_pane::PageDialog;

    use super::*;

    fn dialog(id: u64, kind: DialogKind) -> PageDialog {
        PageDialog {
            id,
            kind,
            origin: "https://acme.dev:8443".into(),
            message: "Sure?".into(),
            default_text: "Untitled".into(),
        }
    }

    fn page(kinds: &[DialogKind]) -> TabPromptState {
        let mut page = TabPromptState::default();
        for (id, kind) in kinds.iter().enumerate() {
            page.dialog.opened(dialog(id as u64, *kind), Instant::now());
        }
        page
    }

    fn tell(app: &mut App, page: &TabPromptState) -> bool {
        let asked = of(page).map(|asked| (7, asked)).into_iter().collect();
        told(app, asked, &mut Tx::default())
    }

    #[test]
    fn an_answer_counts_only_once_it_could_be_read() {
        let mut app = App::bare();
        assert!(tell(&mut app, &page(&[DialogKind::Confirm])));
        answered(&mut app, 7, true, &Tx::default());
        assert!(web(&mut app).prompts.contains_key(&7));
        web(&mut app).prompts.get_mut(&7).unwrap().asked.live = true;
        answered(&mut app, 7, true, &Tx::default());
        assert!(web(&mut app).prompts.is_empty());
    }

    #[test]
    fn what_is_typed_lasts_as_long_as_its_question() {
        let mut app = App::bare();
        let mut asks = page(&[DialogKind::Prompt, DialogKind::Prompt]);
        tell(&mut app, &asks);
        let form = &mut web(&mut app).prompts.get_mut(&7).unwrap().form;
        assert_eq!(form.text.text, "Untitled");
        form.text = TextEdit::new("Launch plan");
        assert!(!tell(&mut app, &asks), "nothing new was asked");
        assert_eq!(web(&mut app).prompts[&7].form.text.text, "Launch plan");
        // The one behind it starts over, and can be the last of them.
        asks.dialog.answer(0, true, String::new(), false, Instant::now());
        assert!(tell(&mut app, &asks));
        let next = &web(&mut app).prompts[&7];
        assert_eq!(next.form.text.text, "Untitled");
        assert!(matches!(next.asked.ask, Ask::Dialog { repeat: true, .. }));
        assert!(tell(&mut app, &TabPromptState::default()));
        assert!(web(&mut app).prompts.is_empty());
    }

    #[test]
    fn an_answered_question_fades() {
        let mut app = App::bare();
        app.stage((600.0, 400.0), |app| {
            rune::col().w_full().h_full().children(over(app, 7))
        });
        tell(&mut app, &page(&[DialogKind::Confirm]));
        let mut window = ui_base::offscreen(app);
        for _ in 0..30 {
            window.frame(1.0 / 60.0);
        }
        window.update(|app, tx| {
            tx.animated();
            web(app).prompts.clear();
        });
        let mut leaving = 0;
        for _ in 0..60 {
            window.frame(1.0 / 60.0);
            leaving += usize::from(window.elements().iter().any(|e| e.exiting));
        }
        assert!((3..40).contains(&leaving), "{leaving}");
    }

    /// Chromium's own dialogs, which the React app has: Enter goes ahead, and
    /// what a page suggests is there to be typed over.
    #[test]
    fn a_question_opens_on_what_enter_answers() {
        let opened = |kind| {
            let mut app = App::bare();
            app.stage((600.0, 400.0), |app| over(app, 7).unwrap_or_else(el));
            tell(&mut app, &page(&[kind]));
            let mut window = ui_base::offscreen(app);
            window.update(|app, tx| assert!(focus(app, 7, tx)));
            for _ in 0..4 {
                window.frame(0.1);
            }
            window
        };
        for kind in [DialogKind::Alert, DialogKind::Confirm, DialogKind::Leave] {
            let window = opened(kind);
            let on = window.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
            assert_eq!(on.as_deref(), Some("ask/7/yes"));
        }
        let mut window = opened(DialogKind::Prompt);
        let (key, mods) = (Key::Text("z".into()), Default::default());
        window.key(KeyEvent { key, mods });
        window.frame(0.1);
        assert_eq!(web(&mut window.state).prompts[&7].form.text.text, "z");
    }

    fn drive(app: &mut App, verb: Option<&str>) {
        let payload = json!({ "run": 1, "tab": 7, "verb": verb });
        crate::Browser.event("browser_driven", &payload, app, &mut Tx::default());
    }

    const DIALOGS: [DialogKind; 4] = [
        DialogKind::Alert,
        DialogKind::Confirm,
        DialogKind::Prompt,
        DialogKind::Leave,
    ];

    /// "Delete this project?", in a browser signed in as the reader.
    #[test]
    fn an_agent_never_answers_the_question_its_verb_raised() {
        for kind in DIALOGS {
            let mut app = App::bare();
            app.use_parts(&[&crate::Browser]);
            drive(&mut app, Some("click"));
            tell(&mut app, &page(&[kind]));
            assert_eq!(web(&mut app).prompts.len(), 1, "{kind:?} while the verb runs");
            drive(&mut app, None);
            assert_eq!(web(&mut app).prompts.len(), 1, "{kind:?} once it ended");
            web(&mut app).prompts.get_mut(&7).unwrap().asked.live = true;
            answered(&mut app, 7, false, &Tx::default());
            assert!(web(&mut app).prompts.is_empty(), "{kind:?} by the reader");
        }
    }

    #[test]
    fn an_agent_never_answers_a_question_that_was_up() {
        for kind in DIALOGS {
            let mut app = App::bare();
            app.use_parts(&[&crate::Browser]);
            tell(&mut app, &page(&[kind]));
            for verb in ["snapshot", "click", "open"] {
                drive(&mut app, Some(verb));
                tell(&mut app, &page(&[kind]));
                assert_eq!(web(&mut app).prompts.len(), 1, "{kind:?} at {verb}");
            }
        }
    }

    #[test]
    fn an_agent_is_given_no_permission_or_password() {
        let asks = [
            Ask::Permission {
                origin: "https://acme.dev".into(),
                kinds: vec![PermissionKind::Camera],
            },
            Ask::Password {
                host: "acme.dev".into(),
                realm: String::new(),
                again: false,
            },
        ];
        for ask in asks {
            let mut app = App::bare();
            app.use_parts(&[&crate::Browser]);
            let asked = Asked { id: 1, ask, live: true };
            let tell = |app: &mut App| told(app, [(7, asked.clone())].into(), &mut Tx::default());
            tell(&mut app);
            assert_eq!(web(&mut app).prompts.len(), 1, "the reader's own");
            drive(&mut app, Some("click"));
            assert!(web(&mut app).prompts.is_empty(), "the one it met");
            tell(&mut app);
            assert!(web(&mut app).prompts.is_empty(), "the one its verb raised");
            // The mark outlasts the verb. The reader's own question must not.
            drive(&mut app, None);
            assert!(web(&mut app).driven(7).is_some());
            tell(&mut app);
            assert_eq!(web(&mut app).prompts.len(), 1);
        }
    }

    #[test]
    fn a_page_is_never_let_notify() {
        let mut app = App::bare();
        app.use_parts(&[&crate::Browser]);
        let mut asks = |kinds: &[PermissionKind]| {
            let asked = Asked {
                id: 1,
                ask: Ask::Permission {
                    origin: "https://acme.dev".into(),
                    kinds: kinds.to_vec(),
                },
                live: true,
            };
            told(&mut app, [(7, asked)].into(), &mut Tx::default());
            web(&mut app).prompts.len()
        };
        assert_eq!(asks(&[PermissionKind::Notifications]), 0);
        assert_eq!(asks(&[PermissionKind::Camera]), 1);
    }

    #[test]
    fn tab_goes_round_what_a_question_shows() {
        let stops = |kinds: &[DialogKind]| {
            let mut page = page(kinds);
            if kinds.len() > 1 {
                page.dialog.answer(0, true, String::new(), false, Instant::now());
            }
            super::stops(&of(&page).unwrap().ask)
        };
        assert_eq!(stops(&[DialogKind::Alert]), ["yes"]);
        assert_eq!(stops(&[DialogKind::Leave]), ["no", "yes"]);
        assert_eq!(stops(&[DialogKind::Prompt]), ["text/text", "no", "yes"]);
        assert_eq!(stops(&[DialogKind::Alert, DialogKind::Confirm]), ["stop", "no", "yes"]);
    }

    #[test]
    fn says_who_wants_what() {
        use PermissionKind::*;
        let origin = "https://meet.acme.dev";
        assert_eq!(
            sentence(origin, &[Location]),
            "meet.acme.dev wants to know your location"
        );
        let both = sentence(origin, &[Camera, Microphone]);
        assert_eq!(both, "meet.acme.dev wants to use your camera and microphone");
        assert_eq!(
            sentence("null", &[Notifications]),
            "This page wants to show notifications"
        );
        assert_eq!(site("https://acme.dev:8443").unwrap(), "acme.dev:8443");
    }
}
