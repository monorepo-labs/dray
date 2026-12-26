//! Add server: an SSH line, or an address and its token.

use rune::{El, Side, TextEdit, Tx, col, icon, row, text};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, Item, Layer, Menu, Size, Variant, input, menu_trigger, pill_segmented};
use ui_base::{Action, App, Reply, ServerAsk, Value, json, new_id, type_};
use ui_settings_rows::{command_chip, org_badge};
use ui_vault::{secret_field, secret_form};

use crate::wire::{Failure, Fix, HostKey, Stage};
use crate::{State, host_key, setup, state};

/// The org Add server put its last server in, which the next one starts on.
const LAST_ORG: &str = "dray.addServerOrg";
const ORG_MENU: &str = "add-server/org";
const LINE: &str = "add-server/line";
const URL: &str = "add-server/url";
const TOKEN: &str = "add-server/token";
const NAME: &str = "add-server/name";

pub struct Add {
    /// Which dialog this is, so an add from the last one never lands in the next.
    pub run: u64,
    /// The orgs a new server can go in. None, and the dialog asks nothing.
    pub orgs: Vec<LinkedOrg>,
    pub via_ssh: bool,
    pub line: TextEdit,
    pub url: TextEdit,
    pub token: TextEdit,
    pub name: TextEdit,
    pub stage: Option<Stage>,
    pub failure: Option<Failure>,
    /// Pressing Add starts the setup, and from then on only the buttons leave.
    pub started: bool,
    /// The add out now, by the name Cancel stops it under and no other: the
    /// `dray` CLI adds servers through the same commands.
    pub ticket: Option<String>,
}

/// What an add was pressed with. The fields stay live while it is out, so its
/// answer goes by these and not by what they hold by then. No `Debug`, since it
/// holds a token.
#[derive(Clone)]
pub struct Attempt {
    /// The dialog it was pressed in.
    from: u64,
    via_ssh: bool,
    pub line: String,
    url: String,
    token: String,
    name: String,
    org: Option<LinkedOrg>,
}

impl Add {
    pub fn new(orgs: Vec<LinkedOrg>) -> Add {
        Add {
            run: 0,
            orgs,
            via_ssh: true,
            line: TextEdit::new(""),
            url: TextEdit::new(""),
            token: TextEdit::new(""),
            name: TextEdit::new(""),
            stage: None,
            failure: None,
            started: false,
            ticket: None,
        }
    }

    pub fn attempt(&self, last: Option<&str>) -> Attempt {
        Attempt {
            from: self.run,
            via_ssh: self.via_ssh,
            line: self.line.text.clone(),
            url: self.url.text.clone(),
            token: self.token.text.clone(),
            name: self.name.text.trim().to_string(),
            org: self.org(last).cloned(),
        }
    }

    pub fn busy(&self) -> bool {
        self.ticket.is_some()
    }

    fn ready(&self) -> bool {
        let filled = |e: &TextEdit| !e.text.trim().is_empty();
        if self.via_ssh {
            filled(&self.line)
        } else {
            filled(&self.url) && filled(&self.token)
        }
    }

    /// The org picked last time, while it is still offered, else the first.
    fn org(&self, last: Option<&str>) -> Option<&LinkedOrg> {
        let picked = self.orgs.iter().find(|o| Some(o.id.as_str()) == last);
        picked.or(self.orgs.first())
    }
}

/// `dray server tunnel on` prints the address and the token as one line, so a
/// paste of it fills both fields. Anything else is an address alone.
fn split_connect_line(text: &str) -> (&str, Option<&str>) {
    let mut words = text.split_whitespace();
    let (url, token, rest) = (words.next(), words.next(), words.next());
    match (url, token, rest) {
        (Some(url), Some(token), None) if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) => {
            (url, Some(token))
        }
        _ => (text, None),
    }
}

/// Opens the dialog. Asked again while it is up, only the orgs it offers move.
pub fn open(app: &mut App, orgs: Vec<LinkedOrg>) {
    let state = app.part_mut::<State>();
    match &mut state.add {
        Some(add) => add.orgs = orgs,
        None => {
            state.runs += 1;
            let run = state.runs;
            state.add = Some(Add { run, ..Add::new(orgs) });
        }
    }
}

/// The orgs moved under a dialog that may be open.
pub fn offer(app: &mut App, orgs: Vec<LinkedOrg>) {
    if let Some(add) = &mut app.part_mut::<State>().add {
        add.orgs = orgs;
    }
}

/// Takes the dialog down, and the menu that was open in it.
fn shut(app: &mut App) -> Option<Add> {
    if app.menu(ORG_MENU).is_some() {
        app.menu = None;
    }
    app.part_mut::<State>().add.take()
}

/// The tab has gone. An add still out is let finish, as React's is: its server
/// still goes in the org picked, whatever dialog is open by then.
pub fn abandon(app: &mut App) {
    if let Some(ticket) = shut(app).and_then(|a| a.ticket) {
        app.part_mut::<State>().unseen.insert(ticket);
    }
}

/// The reader walking away. An add still out is stopped, and its answer finds
/// no dialog waiting on it.
pub fn leave(app: &mut App) {
    if let Some(ticket) = shut(app).and_then(|a| a.ticket) {
        app.call("cancel_add_server", json!({ "ticket": ticket }), |_, _, _| {});
    }
}

/// The add's next step, while the dialog waits on one over SSH.
pub fn at_stage(app: &mut App, stage: &Value) {
    let Some(add) = &mut app.part_mut::<State>().add else {
        return;
    };
    if add.busy() && add.via_ssh {
        add.stage = serde::Deserialize::deserialize(stage).ok();
    }
}

pub fn submit(app: &mut App) {
    if let Some(attempt) = attempt(app, |a| a.ready() && !a.busy()) {
        run(app, attempt);
    }
}

fn attempt(app: &mut App, when: fn(&Add) -> bool) -> Option<Attempt> {
    let last = app.prefs.str(LAST_ORG).map(str::to_string);
    let add = app.part_mut::<State>().add.as_ref().filter(|a| when(a))?;
    Some(add.attempt(last.as_deref()))
}

/// Sends an add. One whose dialog went while its host key was saving goes out
/// all the same, with nothing on screen, whatever dialog is open by then.
pub fn run(app: &mut App, tried: Attempt) {
    let ticket = new_id();
    let state = app.part_mut::<State>();
    if let Some(add) = state.add.as_mut().filter(|a| a.run == tried.from) {
        add.ticket = Some(ticket.clone());
        add.started = true;
        add.stage = None;
        add.failure = None;
    } else {
        state.unseen.insert(ticket.clone());
    }
    let name = some(&tried.name);
    let (cmd, args) = if tried.via_ssh {
        (
            "add_ssh_server",
            json!({ "line": tried.line, "name": name, "ticket": ticket }),
        )
    } else {
        (
            "add_server",
            json!({ "url": tried.url, "token": tried.token, "name": name, "ticket": ticket }),
        )
    };
    app.call(cmd, args, move |app, reply, tx| land(app, &ticket, tried, reply, tx));
}

fn some(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// The add's answer, dropped where Cancel already let its ticket go.
pub fn land(app: &mut App, ticket: &str, tried: Attempt, reply: Reply, tx: &mut Tx) {
    let state = app.part_mut::<State>();
    if state.unseen.remove(ticket) {
        // A failure has nowhere to show.
        if let Ok(added) = reply {
            link(app, added_id(&added), tried.org, tx);
        }
        return;
    }
    let Some(add) = state.add.as_mut().filter(|a| a.ticket.as_deref() == Some(ticket)) else {
        return;
    };
    add.ticket = None;
    add.stage = None;
    let failure = match reply {
        Ok(added) => {
            shut(app);
            return link(app, added_id(&added), tried.org, tx);
        }
        Err(e) => Failure::read(&e),
    };
    match &failure.fix {
        Some(Fix::Install) => {
            shut(app);
            return setup::open_new(app, tried.line.trim().to_string(), tried.name, tried.org);
        }
        Some(Fix::TrustHost(key)) => {
            let key = key.clone();
            add.failure = Some(failure);
            return check_key(app, key);
        }
        _ => {}
    }
    add.failure = Some(failure);
}

/// The new server's id, off the row an add answers with.
pub fn added_id(added: &Value) -> String {
    added["id"].as_str().unwrap_or_default().to_string()
}

/// Asks about a host key, over the line as it reads now.
fn check_key(app: &mut App, key: HostKey) {
    if let Some(attempt) = attempt(app, |_| true) {
        host_key::ask(app, attempt.line.clone(), key, host_key::Then::Add(attempt));
    }
}

/// Hands a server just added to whoever links it to `org`.
pub fn link(app: &mut App, server: String, org: Option<LinkedOrg>, tx: &mut Tx) {
    if let Some(org) = org {
        app.act(Action::Server(ServerAsk::Link { server, org }), tx);
    }
}

pub fn view(app: &App, layer: &mut Layer) {
    let Some(add) = state(app).and_then(|s| s.add.as_ref()) else {
        return;
    };
    let about = if add.via_ssh {
        "Run sessions on a machine you can SSH into. Dray uses your existing key."
    } else {
        "Connect by the address dray server tunnel on prints, or any running Dray server."
    };
    let mut dialog = Dialog::new("add-server", "Add server")
        .description(about)
        .no_cross()
        .child(form(app, add));
    if add.started {
        dialog = dialog.held();
    }
    dialog.build(app.look(), layer, |app: &mut App, _| leave(app));
    org_menu(app, add, layer);
}

fn form(app: &App, add: &Add) -> El {
    let look = app.look();
    let mut form = col().gap(12.0);
    if let Some(org) = add.org(app.prefs.str(LAST_ORG)) {
        form = form.child(
            col()
                .gap(6.0)
                .child(label(app, "Organization"))
                .child(orgs(app, add, org)),
        );
    }
    if add.via_ssh {
        let hint = "The line you log in with. -p and ~/.ssh/config names work.";
        form = form.child(field(app, LINE, "SSH", hint, &add.line, "ssh root@203.0.113.7", |e| {
            e.autofocus().on_edit_opt(|app: &mut App| editing(app, |a| &mut a.line))
        }));
    } else {
        let hint = "Paste the whole line it prints and the token fills in too.";
        form = form
            .child(field(
                app,
                URL,
                "Address",
                hint,
                &add.url,
                "wss://…relay.drayhq.com",
                |e| {
                    e.autofocus()
                        .on_edit_opt(|app: &mut App| editing(app, |a| &mut a.url))
                        .on_input_change(|app: &mut App, _| split(app))
                },
            ))
            .child(field(
                app,
                TOKEN,
                "Token",
                "In serve-token, in the server's Dray directory.",
                &add.token,
                "",
                |e| {
                    let field = e.secure().on_edit_opt(|app: &mut App| editing(app, |a| &mut a.token));
                    secret_field(&format!("{TOKEN}/text"), field)
                },
            ));
    }
    let hint = "Optional. Names this server in a session's tab and after its projects.";
    form = form.child(field(app, NAME, "Name", hint, &add.name, "vps", |e| {
        e.on_edit_opt(|app: &mut App| editing(app, |a| &mut a.name))
    }));
    if let Some(failure) = &add.failure {
        form = form.child(failed(app, failure));
    }
    let other = if add.via_ssh {
        "Use an address and token instead"
    } else {
        "Use an SSH login instead"
    };
    let other = Button::new("add-server/other")
        .label(other)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .disabled(add.busy())
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| switch_way(app, tx));
    let go = match (&add.failure, add.stage) {
        _ if add.busy() => add.stage.unwrap_or(Stage::Connecting).label(),
        (Some(_), _) => "Try again",
        _ => "Add",
    };
    let cancel = Button::new("add-server/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .build(look)
        .on_press(|app: &mut App| leave(app));
    let go = Button::new("add-server/go")
        .label(go)
        .disabled(add.busy() || !add.ready())
        .build(look)
        .on_press(|app: &mut App| submit(app));
    let form = form
        .child(other.ml(-8.0).self_start())
        .child(row().justify_end().gap(8.0).child(cancel).child(go));
    secret_form(app, form, &[format!("{TOKEN}/text")])
}

fn editing(app: &mut App, field: fn(&mut Add) -> &mut TextEdit) -> Option<&mut TextEdit> {
    app.part_mut::<State>().add.as_mut().map(field)
}

fn split(app: &mut App) {
    let Some(add) = &mut app.part_mut::<State>().add else {
        return;
    };
    let (url, Some(token)) = split_connect_line(&add.url.text) else {
        return;
    };
    let (url, token) = (url.to_string(), TextEdit::new(token));
    // In place, or the caret leaves the field and Return adds nothing.
    add.url.amend_text(url);
    add.token = token;
}

fn switch_way(app: &mut App, tx: &mut Tx) {
    let Some(add) = &mut app.part_mut::<State>().add else {
        return;
    };
    add.via_ssh = !add.via_ssh;
    add.failure = None;
    let first = if add.via_ssh { LINE } else { URL };
    tx.focus_when_shown(format!("{first}/text"), true);
}

fn failed(app: &App, failure: &Failure) -> El {
    let look = app.look();
    let said = text(failure.message.clone())
        .font(type_::UI)
        .color(look.c.destructive)
        .selectable(true)
        .wrap();
    let fix = match &failure.fix {
        Some(Fix::Copy { command }) => Some(command_chip(app, "add-server/fix", command)),
        Some(Fix::TrustHost(_)) => Some(
            Button::new("add-server/check-key")
                .label("Check the host key")
                .variant(Variant::Secondary)
                .size(Size::Sm)
                .build(look)
                .on_press(|app: &mut App| {
                    let add = app.part_mut::<State>().add.as_ref();
                    let asked = add.and_then(|a| match &a.failure.as_ref()?.fix {
                        Some(Fix::TrustHost(key)) => Some(key.clone()),
                        _ => None,
                    });
                    if let Some(key) = asked {
                        check_key(app, key);
                    }
                }),
        ),
        _ => None,
    };
    col().items_start().gap(6.0).child(said).children(fix)
}

fn label(app: &App, name: &str) -> El {
    text(name)
        .font(type_::medium(type_::UI))
        .color(app.look().var("--popover-foreground"))
}

/// A named field with a line under it. Pressing either word lands in the field, as a `<label>` does.
fn field(
    app: &App,
    key: &'static str,
    name: &str,
    hint: &str,
    edit: &TextEdit,
    placeholder: &str,
    shape: impl FnOnce(El) -> El,
) -> El {
    let look = app.look();
    let lands = move |e: El| {
        e.focusable(false).on_press(move |_: &mut App, tx: &mut Tx| {
            tx.focus(format!("{key}/text"), true);
        })
    };
    let said = name.to_string();
    let field = input(look, key, edit, placeholder, |e| {
        shape(e).label(said).on_submit(|app: &mut App, _| submit(app))
    });
    let hint = text(hint).font(type_::UI).color(look.c.muted_foreground).wrap();
    col()
        .gap(6.0)
        .child(lands(label(app, name)))
        .child(field)
        .child(lands(hint))
}

fn pick_org(app: &mut App, id: &str) {
    app.prefs.set(LAST_ORG, id);
}

/// Two orgs side by side as a segmented control; past two, a menu. One is a menu of one, as React's is.
fn orgs(app: &App, add: &Add, picked: &LinkedOrg) -> El {
    let look = app.look();
    let named = |org: &LinkedOrg, ink| text(org.name.clone()).font(type_::UI).color(ink).truncate();
    if let [a, b] = add.orgs.as_slice() {
        let option = |org: &LinkedOrg| {
            let name = if org.id == picked.id {
                named(org, look.c.foreground)
            } else {
                crate::tailnet::quiet(look, named(org, look.c.foreground))
            };
            let content = row()
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(org_badge(app.look(), Some(org)))
                .child(name);
            (org.name.clone(), content)
        };
        let ids = [a.id.clone(), b.id.clone()];
        let at = (b.id == picked.id) as usize;
        let options = vec![option(a), option(b)];
        return pill_segmented(look, ORG_MENU, "Organization", options, at, |i, segment| {
            let id = ids[i].clone();
            // The caret stays in the field, so the reader types on after picking.
            segment
                .preserve_focus_on_press(true)
                .on_press(move |app: &mut App| pick_org(app, &id))
        })
        .self_start()
        .max_w_full();
    }
    let name = text(picked.name.clone())
        .font(rune::TextStyle {
            size: 14.0,
            line_height: 20.0,
            ..type_::medium(type_::UI)
        })
        .color(look.c.foreground)
        .truncate()
        .grow(1.0)
        .min_w(0.0);
    let chevron = icon(&lucide::CHEVRON_DOWN, 16.0).color(look.c.muted_foreground);
    let trigger = Button::new(ORG_MENU)
        .name(picked.name.clone())
        .variant(Variant::Outline)
        .menu_open(app.menu(ORG_MENU).is_some())
        .build(look)
        .justify_start()
        .child(org_badge(app.look(), Some(picked)))
        .child(name)
        .child(chevron);
    menu_trigger(trigger, |app: &mut App, _| {
        app.open_menu(ORG_MENU, At::Key(ORG_MENU.into(), Side::Bottom))
    })
}

fn org_menu(app: &App, add: &Add, layer: &mut Layer) {
    let Some(menu) = app.menu(ORG_MENU) else {
        return;
    };
    let picked = add.org(app.prefs.str(LAST_ORG)).map(|o| o.id.clone());
    let ink = app.look().var("--popover-foreground");
    let rows = add.orgs.iter().map(|org| {
        let id = org.id.clone();
        let mut item = Item::new(org.name.clone())
            .lead(org_badge(app.look(), Some(org)))
            .truncate();
        if picked.as_ref() == Some(&org.id) {
            item = item.trail(icon(&lucide::CHECK, 14.0).color(ink));
        }
        item.on_select(move |app: &mut App, _| pick_org(app, &id)).into()
    });
    // As wide as its trigger: the dialog's 400, less its border and padding.
    Menu::new(ORG_MENU, menu.at.clone(), rows.collect())
        .width(358.0)
        .build(app.look(), layer, |app: &mut App, _| app.menu = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "4f1c9a7e2b6d0c3f8a5e1d7b9c2a4f6e4f1c9a7e2b6d0c3f8a5e1d7b9c2a4f6e";

    #[test]
    fn a_pasted_connect_line_fills_both_fields() {
        let pasted = format!("  wss://m7q2.relay.drayhq.com {TOKEN}\n");
        assert_eq!(
            split_connect_line(&pasted),
            ("wss://m7q2.relay.drayhq.com", Some(TOKEN))
        );
    }

    #[test]
    fn anything_else_is_an_address_alone() {
        for text in ["wss://m7q2", "wss://m7q2 abc", &format!("wss://m7q2 {TOKEN} more"), ""] {
            assert_eq!(split_connect_line(text), (text, None));
        }
    }

    #[test]
    fn the_last_org_picked_is_offered_while_it_is_still_there() {
        let org = |id: &str| LinkedOrg {
            id: id.into(),
            name: id.into(),
            slug: id.into(),
        };
        let add = Add::new(vec![org("a"), org("b")]);
        let picked = |last| add.org(last).map(|o| o.id.as_str());
        assert_eq!(picked(Some("b")), Some("b"));
        assert_eq!(picked(Some("gone")), Some("a"));
        assert_eq!(picked(None), Some("a"));
        assert_eq!(Add::new(vec![]).org(Some("a")), None);
    }
}
