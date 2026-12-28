//! Who the app is signed in to drayhq.com as (`AccountCard.tsx`, and the reads
//! of `useOrgLink.ts` it stands on).

use std::time::Duration;

use rune::{Cursor, El, Side, TextStyle, Tx, col, el, icon, row, text};
use serde::Deserialize;
use ui_base::faces::pictured;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Dialog, Entry, Item, Menu, Size, Variant, focus_ring, menu_trigger};
use ui_base::sign_in::gates_sign_in;
use ui_base::theme::Theme;
use ui_base::{Action, App, error_text, fade, json, radius, type_};

use crate::{later, marks, section};

/// The servers' own recheck interval with drayhq.com.
const RECHECK: Duration = Duration::from_secs(60);
const MENU: &str = "account/menu";
const TRIGGER: &str = "account/trigger";
/// What copy calls the machine the app runs on.
const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct User {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    /// Absent from a server still on the build before it.
    #[serde(default)]
    pub providers: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Account {
    user: Option<User>,
}

#[derive(Default)]
pub struct State {
    /// How many of this part's places are on screen. Nothing is read while none is.
    shown: u32,
    /// Moves on as they all leave, so a read or a timer from before lands nowhere.
    visit: u64,
    /// `None` until the server answers, and for one too old to know the command.
    account: Option<Account>,
    /// Why it isn't known, where the read failed.
    unread: Option<String>,
    linked: bool,
    /// "Sign out of Dray?" is up.
    pub asking: bool,
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

pub fn user(app: &App) -> Option<&User> {
    state(app).account.as_ref()?.user.as_ref()
}

/// Nobody is signed in, and the server has said so.
pub fn signed_out(app: &App) -> bool {
    matches!(state(app).account, Some(Account { user: None }))
}

/// Why nobody can say who is signed in.
pub fn unread(app: &App) -> Option<&str> {
    state(app).unread.as_deref()
}

/// One of the two places came on screen.
pub fn show(app: &mut App) {
    let state = app.part_mut::<State>();
    state.shown += 1;
    if state.shown == 1 {
        state.visit += 1;
        state.account = None;
        state.unread = None;
        state.linked = false;
        read(app, false);
        recheck(app);
    } else if state.account.is_none() {
        read_account(app, false);
    }
}

/// One of them left it.
pub fn hide(app: &mut App) {
    let state = app.part_mut::<State>();
    state.shown = state.shown.saturating_sub(1);
}

/// A change made on the site sends no event: the server only rechecks when
/// asked, at most once a minute, so ask that often while shown.
fn recheck(app: &App) {
    let visit = state(app).visit;
    later(app, RECHECK, move |app| {
        if state(app).visit == visit && state(app).shown > 0 {
            read(app, true);
            recheck(app);
        }
    });
}

/// `keep` holds on to the last answer where this read fails, so a blip never
/// blanks the row; the first read's failure is what marks a server too old.
pub fn read(app: &mut App, keep: bool) {
    read_account(app, keep);
    read_link(app, keep);
}

pub fn changed(app: &mut App, event: &str) {
    match event {
        "account_changed" => read_account(app, false),
        "org_link_changed" => read_link(app, false),
        _ => {}
    }
}

/// The visit a read is for, or `None` where nothing should be read now.
fn reading(app: &App) -> Option<u64> {
    let state = state(app);
    (state.shown > 0 && app.connected()).then_some(state.visit)
}

fn read_account(app: &mut App, keep: bool) {
    let Some(visit) = reading(app) else { return };
    app.call("account_state", json!({}), move |app, reply, _| {
        if reading(app) != Some(visit) {
            return;
        }
        let reply = reply
            .map_err(|e| error_text(&e))
            .and_then(|r| serde_json::from_value(r).map_err(|e| e.to_string()));
        match reply {
            Ok(account) => {
                let state = app.part_mut::<State>();
                state.account = Some(account);
                state.unread = None;
            }
            Err(_) if keep => return,
            Err(e) => {
                log::debug!("account_state: {e}");
                let state = app.part_mut::<State>();
                state.account = None;
                state.unread = Some(e);
            }
        }
        // The menu goes with the card, or it would be up again when the card is.
        if user(app).is_none() && app.menu(MENU).is_some() {
            app.menu = None;
        }
        section::follow_account(app);
    });
}

fn read_link(app: &mut App, keep: bool) {
    let Some(visit) = reading(app) else { return };
    app.call("org_link_state", json!({}), move |app, reply, _| {
        if reading(app) != Some(visit) {
            return;
        }
        match reply {
            Ok(link) => app.part_mut::<State>().linked = !link["linked"].is_null(),
            Err(_) if keep => {}
            Err(_) => app.part_mut::<State>().linked = false,
        }
    });
}

/// The card, or the Sign in row signed out. Empty, and out of its column's
/// flow, until the server answers.
pub fn card(app: &App) -> El {
    let state = state(app);
    let body = match &state.account {
        Some(Account { user: Some(user) }) => Some(signed_in(app, user)),
        // The gate is what signs in, so a build without one (dev) offers no row.
        Some(_) if gates_sign_in() => Some(sign_in_row(app.look())),
        _ => None,
    };
    let place = if body.is_some() {
        col().w_full().pb(12.0)
    } else {
        el().absolute(0.0, 0.0)
    };
    place
        .key("account")
        .children(body)
        .on_mount(|app: &mut App, _| show(app))
        .on_unmount(|app: &mut App, _| {
            app.part_mut::<State>().asking = false;
            if app.menu(MENU).is_some() {
                app.menu = None;
            }
            hide(app);
        })
}

/// The shape the card and the Sign in row share.
fn line(look: &Theme, key: &str, held: bool) -> El {
    let lit = look.var_or("--fill-soft", look.var("--sidebar-accent"));
    let e = row()
        .key(key)
        .role("button")
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(6.0)
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .hover_fill(lit);
    focus_ring(look, if held { e.fill(lit) } else { e })
}

fn names(look: &Theme, name: &str, under: Option<&str>) -> El {
    let under = under.map(|under| text(under).font(type_::XS).color(look.c.muted_foreground).truncate());
    let name = text(name)
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .truncate();
    col().grow(1.0).min_w(0.0).child(name).children(under)
}

/// The card's place while signed out: the one way back to the gate after Skip.
fn sign_in_row(look: &Theme) -> El {
    let quiet = look.c.muted_foreground;
    let disc = row()
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .fill(fade(quiet, 0.15))
        .child(icon(&lucide::USER_ROUND, 16.0).color(quiet));
    line(look, "account/sign-in", false)
        .child(disc)
        .child(names(look, "Sign in", Some("Not signed in")))
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::SignIn, tx))
}

fn signed_in(app: &App, user: &User) -> El {
    let look = app.look();
    let open = app.menu(MENU).is_some();
    if open {
        menu(app, user);
    }
    if state(app).asking {
        ask(app);
    }
    let email = user.email.as_deref().filter(|e| !e.is_empty());
    let trigger = line(look, TRIGGER, open)
        .expanded(open)
        .child(avatar(look, user, 28.0))
        .child(names(look, &user.name, email))
        .child(icon(&lucide::CHEVRONS_UP_DOWN, 14.0).color(look.c.muted_foreground));
    menu_trigger(trigger, |app: &mut App, _| {
        app.open_menu(MENU, At::Key(TRIGGER.into(), Side::Bottom))
    })
}

/// The account's picture, over its initials until it loads or where it never does.
fn avatar(look: &Theme, user: &User, size: f32) -> El {
    // Geist's ascent less its descent is its cap height, so a line box centred
    // on the disc centres the capitals.
    let letters = text(initials(&user.name))
        .font(TextStyle {
            line_height: size,
            ..type_::medium(TextStyle::new(size * 0.4, 400.0))
        })
        .color(look.c.background);
    let disc = row()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .a11y_hidden()
        .fill(look.c.muted_foreground)
        .child(letters);
    let url = user.image.as_deref().filter(|url| !url.is_empty());
    pictured(disc, size, url)
}

/// First and last name's.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let Some(first) = words.next() else { return "?".into() };
    let letters = [Some(first), words.next_back()];
    letters
        .into_iter()
        .flatten()
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// The sign-ins the site reports, as the menu names them. An account with
/// neither signed in with email, the only other way in.
fn ways(user: &User) -> Vec<&'static str> {
    let linked = user.providers.as_deref().unwrap_or_default();
    let has = |id: &str| linked.iter().any(|p| p == id);
    let social: Vec<_> = [("github", "GitHub"), ("google", "Google")]
        .into_iter()
        .filter_map(|(id, label)| has(id).then_some(label))
        .collect();
    if social.is_empty() { vec!["email"] } else { social }
}

/// The row already says who; the menu says only how, and the way out.
fn menu(app: &App, user: &User) {
    let look = app.look();
    let ink = look.c.muted_foreground;
    let ways = ways(user);
    let glyphs = ways.iter().map(|way| match *way {
        "GitHub" => icon(&dray::GIT_HUB, 14.0).color(ink),
        "Google" => marks::google(14.0),
        _ => icon(&lucide::MAIL, 14.0).color(ink),
    });
    let said = text(format!("Signed in with {}", ways.join(" and ")))
        .font(type_::XS)
        .color(ink)
        .truncate()
        .shrink();
    let how = row()
        .gap(8.0)
        .items_center()
        .child(row().gap(4.0).items_center().children(glyphs))
        .child(said);
    let entries = vec![
        Entry::El(how.px(6.0).py(4.0)),
        Entry::Separator,
        Item::new("Sign out…")
            .on_select(|app: &mut App, _: &mut Tx| app.part_mut::<State>().asking = true)
            .into(),
    ];
    app.float(|layer| {
        Menu::new(MENU, At::Key(TRIGGER.into(), Side::Bottom), entries)
            .build(look, layer, |app: &mut App, _| app.menu = None);
    });
}

fn ask(app: &App) {
    let look = app.look();
    let mut said = "You can sign in again, or skip and keep using Dray.".to_string();
    if state(app).linked {
        said += &format!(" This {MACHINE} stays linked.");
    }
    let button = |key: &str, label: &str, variant| {
        Button::new(key)
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
            .build(look)
    };
    let shut = |app: &mut App, _: &mut Tx| app.part_mut::<State>().asking = false;
    let cancel = button("account/keep", "Cancel", Variant::Outline)
        .autofocus()
        .on_press(shut);
    let sign_out = button("account/sign-out", "Sign out", Variant::Danger).on_press(sign_out);
    app.float(|layer| {
        Dialog::alert("account/ask", "Sign out of Dray?")
            .description(said)
            .footer([cancel, sign_out])
            .build(look, layer, shut);
    });
}

/// Forgets the account, leaves this machine's link alone, and lands on the gate.
fn sign_out(app: &mut App, tx: &mut Tx) {
    app.part_mut::<State>().asking = false;
    app.act(Action::SignedOut, tx);
    app.call("account_sign_out", json!({}), |_, reply, _| {
        if let Err(e) = reply {
            log::error!("account_sign_out: {}", error_text(&e));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_the_first_and_last_names() {
        let cases = [
            ("Ada Lovelace", "AL"),
            ("ada", "A"),
            ("  Ada  King Lovelace ", "AL"),
            ("", "?"),
            ("  ", "?"),
        ];
        for (name, want) in cases {
            assert_eq!(initials(name), want, "{name:?}");
        }
    }

    #[test]
    fn says_every_way_in_and_email_where_there_is_no_other() {
        let user = |providers: Option<&[&str]>| User {
            id: "u".into(),
            name: "Ada".into(),
            email: None,
            image: None,
            providers: providers.map(|p| p.iter().map(|p| p.to_string()).collect()),
        };
        assert_eq!(ways(&user(Some(&["google", "github"]))), ["GitHub", "Google"]);
        assert_eq!(ways(&user(Some(&["google"]))), ["Google"]);
        assert_eq!(ways(&user(Some(&["credential"]))), ["email"]);
        assert_eq!(ways(&user(None)), ["email"]);
    }
}
