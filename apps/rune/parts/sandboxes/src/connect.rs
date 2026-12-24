//! Connecting a provider: open it to make a key, or paste one, kept on the
//! server picked: this machine, or one a bot lives on.

use futures::FutureExt;
use rune::{El, Side, TextEdit, TextStyle, Tx, col, icon, row, text};
use ui_base::cloud::{Error, LOCAL, ServerStatus, provider_of, since};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, Item, Menu, Size, Variant, input, menu_trigger, spinner};
use ui_base::{App, radius, type_};
use ui_vault::{secret_field, secret_form};

use crate::marks::{self, titled};
use crate::stand_in::updates::{failure_line, update_line};
use crate::state::{State, changed, fresh, needs, pick_server, release, server_of};

pub struct Connect {
    /// The account the key replaces, or the provider a new one is on.
    id: String,
    /// A new account, whose id the server picks.
    add: bool,
    step: Step,
    key: TextEdit,
    on: String,
    busy: bool,
    /// With the release its server ran: back on a newer one, a refusal no
    /// longer holds.
    error: Option<(Error, Option<String>)>,
    n: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Choose,
    Key,
}

/// Where each provider makes an API key: a plugin's says in its manifest, or nowhere.
fn key_page(app: &App, provider: &str) -> Option<String> {
    let page = match provider {
        "boat" => "https://boat.dev/dashboard?tab=api-keys",
        "instabox" => "https://dashboard.instabox.sh/api-keys",
        "agent37" => "https://www.agent37.com/dashboard",
        "e2b" => "https://e2b.dev/dashboard?tab=keys",
        id => return app.cloud.plugin_of(id)?.plugin.key_url,
    };
    Some(page.into())
}

/// The servers a key could go on: this machine and every one added here, never
/// a task's machine. A plugin is a server's own, so its key goes on one holding it.
fn servers(app: &App, provider: &str) -> Vec<String> {
    let mine = |s: &ui_base::cloud::Server| s.on && !s.cloud && s.via.is_none() && s.status == ServerStatus::Connected;
    let others = app.cloud.servers().into_iter().filter(mine).map(|s| s.id);
    let mut all: Vec<String> = std::iter::once(LOCAL.into()).chain(others).collect();
    if let Some(p) = app.cloud.plugin_of(provider) {
        all.retain(|id| p.copy_on(id).is_some());
    }
    all
}

fn start(app: &mut App, id: &str, add: bool, server: String) {
    let provider = provider_of(id);
    let holding = app.cloud.plugin_of(provider);
    let on = match holding.as_ref().and_then(|p| p.servers().next()) {
        Some(first) if holding.as_ref().is_some_and(|p| p.copy_on(&server).is_none()) => first.into(),
        _ => server,
    };
    let step = if key_page(app, provider).is_some() {
        Step::Choose
    } else {
        Step::Key
    };
    let n = fresh(app);
    app.part_mut::<State>().connect = Some(Connect {
        id: id.into(),
        add,
        step,
        key: TextEdit::new(""),
        on,
        busy: false,
        error: None,
        n,
    });
}

/// Another account on `provider`, new or its first.
pub fn add(app: &mut App, provider: &str) {
    start(app, provider, true, LOCAL.into());
}

/// `id`'s own key: its first, or one in its place.
pub fn replace(app: &mut App, id: &str) {
    let server = server_of(app, id);
    start(app, id, false, server);
}

impl Connect {
    fn needs(&self) -> &'static str {
        if self.add {
            since::SANDBOX_ACCOUNTS
        } else {
            needs(&self.id)
        }
    }

    fn old(&self, app: &App, server: &str) -> bool {
        app.cloud.server_older_than(server, self.needs())
    }

    fn error(&self, app: &App) -> Option<&Error> {
        let (error, ran) = self.error.as_ref()?;
        (*ran == release(app, &self.on)).then_some(error)
    }

    fn too_old(&self, app: &App) -> bool {
        self.old(app, &self.on) || self.error(app).is_some_and(|e| e.too_old.as_ref() == Some(&self.on))
    }

    fn can_submit(&self, app: &App) -> bool {
        !self.busy && !self.key.text.trim().is_empty() && !self.too_old(app)
    }
}

pub fn submit(app: &mut App, tx: &mut Tx) {
    let Some(c) = app.part::<State>().and_then(|s| s.connect.as_ref()) else {
        return;
    };
    if !c.can_submit(app) {
        return;
    }
    let (id, on, key, n, new) = (c.id.clone(), c.on.clone(), c.key.text.clone(), c.n, c.add);
    let Some(c) = &mut app.part_mut::<State>().connect else {
        return;
    };
    c.busy = true;
    c.error = None;
    tx.instant();
    let answer = if new {
        app.cloud.add_sandbox(&id, &on, &key)
    } else {
        let took = app.cloud.sandbox_api(&id).connect(&on, &key);
        took.map(|r| r.map(|_| id)).boxed()
    };
    app.wait(answer, move |app, reply, tx| {
        let ran = release(app, &on);
        let open = app.part_mut::<State>().connect.as_mut().filter(|c| c.n == n);
        match reply {
            Ok(id) => {
                if open.is_some() {
                    close(app, tx);
                }
                pick_server(app, &id, &on);
                changed(app, &id);
                drop(app.cloud.refresh_sandboxes());
            }
            Err(e) => {
                if let Some(c) = open {
                    c.busy = false;
                    c.error = Some((e, ran));
                }
            }
        }
    });
}

fn change(app: &mut App, f: impl FnOnce(&mut Connect)) {
    if let Some(c) = &mut app.part_mut::<State>().connect {
        f(c);
    }
}

/// The key step, its field focused: the dialog is open already, so the field's
/// own autofocus says nothing.
fn to_key(app: &mut App, tx: &mut Tx) {
    change(app, |c| c.step = Step::Key);
    tx.instant();
    tx.focus("connect/api-key/text", tx.by_keys());
}

/// The key step with `key` in it, for a snapshot.
pub fn at_key(app: &mut App, key: TextEdit) {
    change(app, |c| {
        c.step = Step::Key;
        c.key = key;
    });
}

/// As if no answer had come yet, for a snapshot.
pub fn unanswered(c: &mut Option<Connect>) {
    if let Some(c) = c {
        c.busy = true;
        c.error = None;
    }
}

const TITLE: TextStyle = TextStyle {
    size: 18.0,
    line_height: 28.0,
    tracking: -0.18,
    ..type_::medium(type_::UI)
};

/// The open dialog, floated over the window.
pub fn draw(app: &App) {
    let Some(c) = app.part::<State>().and_then(|s| s.connect.as_ref()) else {
        return;
    };
    let label = app.cloud.provider_label(provider_of(&c.id));
    let title = format!("Connect {label}");
    let mark = marks::sandbox(app, &c.id, 16.0);
    let dialog = match c.step {
        Step::Choose => Dialog::new("connect", title.clone())
            .width(400.0)
            .heading(choose(app, c, title, label)),
        Step::Key => Dialog::new("connect", title.clone())
            .width(440.0)
            .heading(titled(app, mark, title))
            .child(key_form(app, c)),
    };
    app.float(|layer| dialog.build(app.look(), layer, close));
}

/// React drops a new account's dialog whole and only fades an account's own.
fn close(app: &mut App, tx: &mut Tx) {
    match app.part_mut::<State>().connect.take() {
        Some(c) if !c.add => tx.animated(),
        _ => tx.instant(),
    }
}

fn choose(app: &App, c: &Connect, title: String, label: String) -> El {
    let look = app.look();
    let ink = look.c.button_primary_foreground;
    let page = key_page(app, provider_of(&c.id));
    let open = Button::new("connect/open")
        .label(format!("Open {label}"))
        .trailing(icon(&lucide::ARROW_UP_RIGHT, 16.0).color(ink))
        .build(look)
        .w_full()
        .autofocus()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            if let Some(page) = &page {
                // The system's browser, where the reader is signed in.
                if let Err(e) = tx.open_url(page) {
                    log::warn!("could not open the key page: {e:?}");
                }
            }
            to_key(app, tx);
        });
    let have = Button::new("connect/have")
        .label("I have a key")
        .variant(Variant::Ghost)
        .build(look)
        .w_full()
        .on_press(to_key);
    let tile = row()
        .size(56.0, 56.0)
        .center()
        .radius(radius::XXL)
        .fill(look.c.veil_raised)
        .child(marks::sandbox(app, &c.id, 28.0));
    col()
        .w_full()
        .items_center()
        .gap(20.0)
        .px(12.0)
        .pt(24.0)
        .pb(12.0)
        .child(tile)
        .child(text(title).font(TITLE).color(look.var("--popover-foreground")).wrap())
        .child(col().w(240.0).gap(8.0).child(open).child(have))
}

fn key_form(app: &App, c: &Connect) -> El {
    let look = app.look();
    let label = |s: &str| {
        text(s)
            .font(type_::medium(type_::UI))
            .color(look.var("--popover-foreground"))
    };
    let key = input(look, "connect/api-key", &c.key, "", |field| {
        secret_field(KEY_FIELD, field)
            .label("API key")
            .secure()
            .autofocus()
            .on_edit_opt(|app: &mut App| app.part_mut::<State>().connect.as_mut().map(|c| &mut c.key))
            .on_submit(submit)
    });
    let too_old = c.too_old(app);
    let said = if too_old {
        Some(update_line(app, "connect", &c.on, look.var("--popover-foreground")))
    } else {
        c.error(app)
            .map(|e| failure_line(app, "connect", e, look.var("--popover-foreground")))
    };
    let back = key_page(app, provider_of(&c.id)).map(|_| {
        Button::new("connect/back")
            .label("Back")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look)
            .on_press(|app: &mut App, tx: &mut Tx| {
                change(app, |c| c.step = Step::Choose);
                tx.instant();
            })
    });
    let mut go = Button::new("connect/submit")
        .name("Connect")
        .size(Size::Sm)
        .disabled(!c.can_submit(app));
    go = if c.busy {
        go.leading(spinner(16.0, look.c.button_primary_foreground))
    } else {
        go.label("Connect")
    };
    let keep = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label("Keep the key on").grow(1.0))
        .child(server_menu(app, c));
    let end = row()
        .key("connect/end")
        .w_full()
        .justify_end()
        .gap(8.0)
        .pt(4.0)
        .children(back)
        .child(go.build(look).on_press(submit));
    let form = col()
        .key("connect/form")
        .w_full()
        .gap(16.0)
        .child(col().w_full().gap(8.0).child(label("API key")).child(key.w_full()))
        .child(keep)
        .children(said)
        .child(end);
    secret_form(app, form, &[KEY_FIELD.into()])
}

const KEY_FIELD: &str = "connect/api-key/text";

const MENU: &str = "connect/server";

fn server_menu(app: &App, c: &Connect) -> El {
    let look = app.look();
    let ink = look.c.foreground;
    let button = Button::new(MENU)
        .leading(icon(marks::server(app, &c.on), 14.0).color(ink))
        .label(app.cloud.server_name(&c.on))
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(ink))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .menu_open(app.menu(MENU).is_some())
        .build(look);
    let button = menu_trigger(button, |app: &mut App, _| {
        app.open_menu(MENU, At::Key(MENU.into(), Side::Bottom))
    });
    let Some(open) = app.menu(MENU) else { return button };
    let ink = look.var("--popover-foreground");
    let items = servers(app, provider_of(&c.id)).into_iter().map(|id| {
        let old = c.old(app, &id).then(|| {
            text("Needs update")
                .font(type_::XS)
                .color(look.c.muted_foreground)
                .group_color(look.var("--accent-foreground"))
        });
        let check = (id == c.on).then(|| icon(&lucide::CHECK, 14.0).color(ink));
        Item::new(app.cloud.server_name(&id))
            .lead(icon(marks::server(app, &id), 14.0).color(ink).mr(2.0))
            .trail(row().items_center().gap(8.0).children(old).children(check))
            .on_select(move |app: &mut App, _: &mut Tx| {
                change(app, |c| {
                    c.on = id.clone();
                    c.error = None;
                })
            })
            .into()
    });
    let menu = Menu::new(MENU, open.at.clone(), items.collect())
        .min_width(224.0)
        .align_end()
        .ui_text();
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    button
}

#[cfg(test)]
mod tests {
    use ui_base::json;

    use super::*;
    use crate::fixture::{self, answers_by, connected_boat};
    use crate::state::{self, failed, overview};

    fn dialog(app: &App) -> Option<&Connect> {
        app.part::<State>()?.connect.as_ref()
    }

    fn vps(app: &App, release: &str) {
        let vps = json!([{ "id": "vps", "name": "vps", "on": true, "status": "connected", "release": release }]);
        fixture::servers(app, vps);
    }

    #[test]
    fn a_provider_with_a_key_page_starts_by_offering_it() {
        let mut app = App::bare();
        add(&mut app, "e2b");
        assert!(dialog(&app).unwrap().step == Step::Choose);
        add(&mut app, "mybox");
        assert!(dialog(&app).unwrap().step == Step::Key);
    }

    #[test]
    fn an_empty_key_is_never_sent() {
        let mut app = App::bare();
        add(&mut app, "e2b");
        change(&mut app, |c| c.key = TextEdit::new("  "));
        submit(&mut app, &mut Tx::default());
        assert!(!dialog(&app).unwrap().busy);
    }

    #[test]
    fn a_refused_key_stays_in_its_form_with_why() {
        let mut app = App::bare();
        answers_by(&mut app, &[("sandbox_add", |_| Err(json!("That key was refused")))]);
        add(&mut app, "e2b");
        change(&mut app, |c| c.key = TextEdit::new("k"));
        submit(&mut app, &mut Tx::default());
        let c = dialog(&app).unwrap();
        assert_eq!(c.error(&app), Some(&failed("That key was refused")));
        assert!(c.can_submit(&app));
    }

    #[test]
    fn a_taken_key_closes_the_dialog_and_shows_its_account() {
        let mut app = App::bare();
        connected_boat(&mut app);
        state::open(&mut app);
        add(&mut app, "boat");
        change(&mut app, |c| c.key = TextEdit::new("k"));
        submit(&mut app, &mut Tx::default());
        assert!(dialog(&app).is_none());
        assert!(overview(&app, "boat").unwrap().ready(&app));
    }

    #[test]
    fn an_older_server_is_asked_to_update_until_it_does() {
        let mut app = App::bare();
        vps(&app, "0.30.1");
        add(&mut app, "boat");
        change(&mut app, |c| {
            c.on = "vps".into();
            c.key = TextEdit::new("k");
        });
        assert!(dialog(&app).unwrap().too_old(&app));
        vps(&app, "0.30.2");
        assert!(dialog(&app).unwrap().can_submit(&app));
        let refused = app.cloud.too_old("vps");
        change(&mut app, |c| c.error = Some((refused, Some("0.30.2".into()))));
        assert!(dialog(&app).unwrap().too_old(&app));
        vps(&app, "0.31.0");
        assert!(!dialog(&app).unwrap().too_old(&app));
    }
}
