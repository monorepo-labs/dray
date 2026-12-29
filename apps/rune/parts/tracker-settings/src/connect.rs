//! `ConnectDialog.tsx`: the one place a tracker is signed in to, raised over
//! whichever page asked. A plugin says who made it, and one not here yet is
//! added before it asks for anything.

use std::collections::BTreeMap;

use dray_core::byo_boat::plugin::{Field, Maker};
use dray_core::issues::plugin::field_url;
use rune::{El, TextDecoration, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Dialog, FieldState, Look, Size, Variant, busy_field, input_box, spinner};
use ui_base::{App, type_};
use ui_issues::{open_or_closed, tracker_icon, tracker_of_id};
use ui_vault::{keep_caret, secret_field, secret_form};

use crate::market::{self, Offer, open_url, plugin_maker};
use crate::offers::{Spot, error_line, listed_icon};
use crate::rows::icon_tile;
use crate::{Done, State, state};

/// The dialog that is up.
pub struct Connect {
    pub offer: Offer,
    /// The list it was raised from, or `None` for the Issues page itself.
    pub from: Option<Spot>,
    pub adding: bool,
    /// Why the last try failed, on the step it was made on.
    pub error: Option<(Step, String)>,
    /// Goes up with each refusal, which can land before a frame ever drew it busy.
    pub refusals: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Its CLI holds the sign-in, so there is nothing to fill in here.
    Cli,
    Form,
    /// A plugin not installed yet, which has no fields to ask for.
    Add,
}

pub fn raise(app: &mut App, offer: Offer, from: Option<Spot>) {
    let state = state(app);
    state.given.clear();
    state.dialog = Some(Connect {
        offer,
        from,
        adding: false,
        error: None,
        refusals: 0,
    });
}

/// Takes the dialog down, and what was typed into it with it.
pub fn drop_dialog(app: &mut App) -> Option<Connect> {
    let state = state(app);
    state.given.clear();
    state.dialog.take()
}

/// For a tracker on the Issues page that was signed out since.
pub fn raise_for_page(app: &mut App, id: &str) {
    let offer = Offer {
        id: id.into(),
        name: ui_issues::data(app).plugins().name(tracker_of_id(id)).into(),
        ..Offer::default()
    };
    raise(app, offer, None);
}

/// Linear's sign-in in a plugin's shape, so one form serves both.
fn linear() -> Field {
    Field {
        id: "key".into(),
        label: "API key".into(),
        secret: true,
        optional: false,
        url: Some("https://linear.app/settings/account/security".into()),
    }
}

fn fields(app: &App, id: &str) -> Option<Vec<Field>> {
    match id {
        "linear" => Some(vec![linear()]),
        _ => Some(ui_issues::data(app).plugins().get(tracker_of_id(id))?.fields.clone()),
    }
}

fn step(app: &App, id: &str) -> Step {
    match fields(app, id) {
        _ if open_or_closed(tracker_of_id(id)) => Step::Cli,
        Some(_) => Step::Form,
        None => Step::Add,
    }
}

fn dialog(app: &App) -> Option<&Connect> {
    app.part::<State>()?.dialog.as_ref()
}

fn busy(app: &App) -> bool {
    dialog(app).is_some_and(|d| d.adding) || ui_issues::data(app).trackers().busy()
}

fn given(app: &App) -> BTreeMap<String, String> {
    let typed = app.part::<State>().map(|s| &s.given);
    let typed = typed.into_iter().flatten();
    typed.map(|(id, edit)| (id.clone(), edit.text.clone())).collect()
}

fn empty(given: &BTreeMap<String, String>, id: &str) -> bool {
    given.get(id).is_none_or(|v| v.trim().is_empty())
}

fn missing(fields: &[Field], given: &BTreeMap<String, String>) -> bool {
    fields.iter().any(|f| !f.optional && empty(given, &f.id))
}

/// Whether the field's page is built from another one still empty, so that one
/// comes first.
fn waits(field: &Field, fields: &[Field], given: &BTreeMap<String, String>) -> bool {
    let names = |id: &str| field.url.as_ref().is_some_and(|u| u.contains(&format!("{{{id}}}")));
    fields.iter().any(|f| names(&f.id) && empty(given, &f.id))
}

fn close(app: &mut App, _: &mut Tx) {
    drop_dialog(app);
}

/// Lands a try made on `step`: its refusal, or the dialog's end and what the
/// page that asked wants next. The dialog can be gone by then, with its page.
pub(crate) fn landed(app: &App, step: Step) -> Done {
    let asked = dialog(app).map(|d| (d.offer.id.clone(), d.from));
    Box::new(move |app, refused, _| {
        let Some((id, from)) = asked else { return };
        let up = state(app).dialog.as_mut().filter(|d| d.offer.id == id);
        match (refused, up) {
            (Some(why), Some(up)) => {
                up.error = Some((step, why));
                up.refusals += 1;
            }
            (Some(_), None) => {}
            (None, up) => {
                if up.is_some() {
                    drop_dialog(app);
                }
                if let Some(spot) = from {
                    spot.connected(app, &id);
                }
            }
        }
    })
}

fn add(app: &mut App, _: &mut Tx) {
    let Some(up) = &mut state(app).dialog else { return };
    let Some(listing) = up.offer.listing.clone() else {
        return;
    };
    up.adding = true;
    up.error = None;
    let landed: Done = Box::new(|app, why, _| {
        if let Some(up) = &mut state(app).dialog {
            up.adding = false;
            up.error = why.map(|why| (Step::Add, why));
        }
    });
    market::install(app, &listing, landed);
}

fn check(app: &mut App, _: &mut Tx) {
    let Some(id) = dialog(app).map(|d| d.offer.id.clone()) else {
        return;
    };
    let landed = landed(app, Step::Cli);
    ui_issues::recheck(app, tracker_of_id(&id), landed);
}

fn secret_keys(fields: &[Field]) -> Vec<String> {
    let secret = fields.iter().filter(|f| f.secret);
    secret.map(|f| format!("{}/text", field_key(&f.id))).collect()
}

fn submit(app: &mut App, tx: &mut Tx) {
    let Some(id) = dialog(app).map(|d| d.offer.id.clone()) else {
        return;
    };
    let (fields, given) = (fields(app, &id).unwrap_or_default(), given(app));
    if busy(app) || missing(&fields, &given) {
        return;
    }
    keep_caret(app, &secret_keys(&fields), tx);
    if let Some(up) = &mut state(app).dialog {
        up.error = None;
    }
    let landed = landed(app, Step::Form);
    ui_issues::connect(app, tracker_of_id(&id), given, landed);
}

fn field_key(id: &str) -> String {
    format!("connect/field/{id}")
}

/// `input.tsx`'s own type, as the kit's inputs have it.
const INPUT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

const MAIN: &str = "connect/main";

/// Focuses the first field still empty, so a paste lands where it is wanted,
/// the last where a refusal left them all filled, and a step with none's own
/// button, so Enter goes on.
fn focus_empty(app: &mut App, tx: &mut Tx) {
    let Some(id) = dialog(app).map(|d| d.offer.id.clone()) else {
        return;
    };
    let fields = match step(app, &id) {
        Step::Form => fields(app, &id).unwrap_or_default(),
        _ => Vec::new(),
    };
    let given = given(app);
    let open: Vec<_> = fields.iter().filter(|f| !waits(f, &fields, &given)).collect();
    let blank = |f: &&&Field| given.get(&f.id).is_none_or(String::is_empty);
    match open.iter().find(blank).or(open.last()) {
        Some(field) => tx.focus(format!("{}/text", field_key(&field.id)), true),
        None => tx.focus(MAIN, tx.by_keys()),
    }
}

/// Draws the dialog over whatever page is up.
pub fn float(app: &App) {
    let Some(up) = dialog(app) else { return };
    let look = app.look();
    let (step, busy) = (step(app, &up.offer.id), busy(app));
    // A plugin's fields arrive while the dialog is already open. A field that
    // kept focus through a check keeps it.
    let settled = el()
        .key(format!("connect/settled/{step:?}/{busy}/{}", up.refusals))
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            let held = tx
                .focused()
                .is_some_and(|key| key.starts_with("connect/field/") && key.ends_with("/text"));
            if !busy && !held {
                focus_empty(app, tx);
            }
        });
    let mut frame =
        Dialog::new("connect-tracker", format!("Connect {}", up.offer.name)).heading(heading(app, up).child(settled));
    let error = up.error.as_ref().filter(|(at, _)| *at == step);
    let error = error.map(|(_, why)| error_line(look, why.clone(), type_::UI));
    let (body, main) = match step {
        Step::Cli => (
            vec![cli_line(look, &up.offer.id)],
            main(look, busy, "Checking…", "Check again", false).on_press(check),
        ),
        Step::Add => {
            let off = up.offer.listing.is_none();
            let label = "Add and continue";
            // Another tracker's write leaves it off without a word of its own.
            let button = if up.adding {
                main(look, true, "Adding…", label, off)
            } else {
                main(look, false, "", label, off || busy)
            };
            (Vec::new(), button.on_press(add))
        }
        Step::Form => {
            let (fields, given) = (fields(app, &up.offer.id).unwrap_or_default(), given(app));
            let body = fields.iter().map(|f| field(app, f, &fields, &given, busy)).collect();
            let button = main(look, busy, "Checking…", "Connect", missing(&fields, &given));
            (body, button.on_press(submit))
        }
    };
    let cancel = Button::new("connect/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .disabled(busy)
        .build(look)
        .on_press(close);
    frame = if step == Step::Form {
        let fields = fields(app, &up.offer.id).unwrap_or_default();
        let form = col()
            .key("connect/form")
            .w_full()
            .gap(16.0)
            .children(body)
            .children(error);
        let form = form.child(row().justify_end().gap(8.0).child(cancel).child(main));
        frame.child(secret_form(app, form, &secret_keys(&fields)))
    } else {
        body.into_iter()
            .chain(error)
            .fold(frame, Dialog::child)
            .footer([cancel, main])
    };
    if busy {
        frame = frame.held().no_cross();
    }
    app.float(|layer| frame.build(look, layer, close));
}

/// The step's own button: a spinner and what it is doing while it runs.
fn main(look: &Look, busy: bool, doing: &str, label: &str, off: bool) -> El {
    let mut button = Button::new(MAIN)
        .label(if busy { doing } else { label })
        .disabled(busy || off);
    if busy {
        button = button.leading(spinner(16.0, look.c.button_primary_foreground));
    }
    button.build(look).focusable(true).press_on_return()
}

fn heading(app: &App, up: &Connect) -> El {
    let look = app.look();
    let offer = &up.offer;
    let plugin = ui_issues::data(app).plugins().get(tracker_of_id(&offer.id));
    let ink = look.var("--popover-foreground");
    let title = text(format!("Connect {}", offer.name))
        .font(type_::medium(type_::UI))
        .color(ink)
        .wrap();
    let made = plugin.is_some() || offer.listing.is_some();
    let maker = made.then(|| maker(look, &offer.name, plugin_maker(plugin, offer.listing.as_ref())));
    row()
        .items_center()
        .gap(8.0)
        .child(icon_tile(
            look,
            tracker_icon(app, tracker_of_id(&offer.id), listed_icon(offer), 16.0, ink),
        ))
        .child(col().shrink().child(title).children(maker))
}

fn maker(look: &Look, name: &str, maker: Option<Maker>) -> El {
    let by = match &maker {
        Some(maker) => format!("by {}", maker.author),
        None => "Plugin from a folder".into(),
    };
    let source = maker.and_then(|m| m.source).filter(|s| !s.is_empty());
    let button = source.map(|source| {
        Button::new("connect/source")
            .name(format!("Open the source of the {name} plugin"))
            .icon(&lucide::EXTERNAL_LINK)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
            .build(look)
            .mt(-4.0)
            .mb(-4.0)
            .help("View source")
            .on_press(move |_: &mut App, tx: &mut Tx| open_url(tx, &source))
    });
    row()
        .h(16.0)
        .items_center()
        .gap(2.0)
        .child(text(by).font(type_::XS).color(look.c.muted_foreground))
        .children(button)
}

/// GitHub and GitLab are read through their own CLI: the reader signs that in,
/// and Check again looks.
fn cli_line(look: &Look, id: &str) -> El {
    let (cli, docs) = match id {
        "github" => ("gh", "https://cli.github.com"),
        _ => ("glab", "https://gitlab.com/gitlab-org/cli#installation"),
    };
    let ink = look.var("--popover-foreground");
    let words = |s: String| text(s).font(type_::UI).color(ink);
    let get = format!("Get {cli}");
    let line = TextDecoration::underline(0..get.len()).offset(2.0);
    let link = text(get)
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .hover_group()
        .group_color(look.c.foreground)
        .text_decoration(line)
        .key("connect/get")
        .role("button")
        .cursor(rune::Cursor::Pointer)
        .on_press(move |_: &mut App, tx: &mut Tx| open_url(tx, docs));
    row()
        .items_center()
        .child(words("Run\u{a0}".into()))
        .child(words(format!("{cli} auth login")).font(type_::UI.mono()))
        .child(words("\u{a0}in a terminal.\u{a0}".into()))
        .child(link)
}

/// What a tracker asks for, with a link to the page it is found on.
fn field(app: &App, field: &Field, all: &[Field], given: &BTreeMap<String, String>, busy: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let key = field_key(&field.id);
    let ink = look.var("--popover-foreground");
    let text_key = format!("{key}/text");
    let mut label = row()
        .child(text(field.label.clone()).font(type_::UI).color(ink))
        .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(text_key.clone(), true))
        .focusable(false);
    if field.optional {
        label = label.child(text("\u{a0}(optional)").font(type_::UI).color(c.muted_foreground));
    }
    let mut head = row().h(20.0).items_center().justify_between().gap(12.0).child(label);
    if field.url.is_some() {
        let url = field_url(field, given);
        let quiet = |e: El| e.color(c.muted_foreground).group_color(c.foreground);
        let get = Button::new(format!("{key}/get"))
            .name("Get it")
            .leading(quiet(text("Get it").font(type_::medium(type_::UI))))
            .trailing(quiet(icon(&lucide::EXTERNAL_LINK, 12.0)))
            .variant(Variant::Ghost)
            .size(Size::Xs)
            .disabled(url.is_none())
            .build(look)
            .mr(-8.0)
            .on_press(move |_: &mut App, tx: &mut Tx| {
                if let Some(url) = &url {
                    open_url(tx, url);
                }
            });
        head = head.child(get);
    }
    let blank = TextEdit::default();
    let edit = app
        .part::<State>()
        .and_then(|s| s.given.get(&field.id))
        .unwrap_or(&blank);
    let waits = waits(field, all, given);
    let (id, secret, name) = (field.id.clone(), field.secret, field.label.clone());
    let name = if field.optional {
        format!("{name} (optional)")
    } else {
        name
    };
    let own = format!("{key}/text");
    let e = text_input(edit, INPUT)
        .key(own.clone())
        .single_line()
        .color(c.foreground)
        .label(name)
        .grow(1.0)
        .no_focus_ring()
        .on_edit(move |app: &mut App| state(app).given.entry(id.clone()).or_default())
        .on_submit(submit)
        .disabled(waits);
    let e = busy_field(e, busy);
    let e = if secret { secret_field(&own, e.secure()) } else { e };
    let boxed = FieldState {
        focused: edit.focused,
        disabled: waits,
        busy,
        ..FieldState::default()
    };
    let shell = input_box(look, &key, boxed, e);
    col().w_full().gap(6.0).child(head).child(shell)
}
