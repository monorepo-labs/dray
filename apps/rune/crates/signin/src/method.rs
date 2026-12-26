//! The fields a sign-in form is made of (`settings/SignInMethod.tsx`).
//!
//! A field's label sits above its control in a narrow form, a dialog, and
//! beside it from 448px up, on the Agents page. React asks the container; here
//! the caller says, with `wide`.

use std::collections::HashMap;
use std::rc::Rc;

use rune::{El, Side, Span, TextEdit, TextStyle, Tx, col, el, icon, rich, row, text};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::kit::{self, At, Button, Item, Menu, Size, Variant, focus_ring, menu_trigger};
use ui_base::{App, Reply, fade, json, radius, type_};
use ui_vault::secret_field;

use crate::machines::{LOCAL, call};
use crate::wire::read;
use crate::{AuthOption, ProviderChoice, SignInChoices};

/// Something a control does.
pub type Act = Rc<dyn Fn(&mut App, &mut Tx)>;
/// What a pick of one of several does, told its id.
pub type Pick = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// From here a form's labels go beside its controls: Tailwind's `@md`.
pub const WIDE: f32 = 448.0;

const LABEL_WIDTH: f32 = 80.0;

/// A labelled control. `centred` lines the two up; a tall one starts level instead.
pub fn field(app: &App, label: &str, wide: bool, centred: bool, control: El) -> El {
    laid_out(name(app, label), wide, centred, control)
}

/// [`field`] under a `<label>`: pressing its word goes to `of`, the control's key.
pub fn labelled(app: &App, label: &str, of: &str, wide: bool, control: El) -> El {
    let to = of.to_string();
    let name = name(app, label)
        .key(format!("{of}/label"))
        .role("none")
        .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(to.clone(), false));
    laid_out(name, wide, true, control)
}

fn name(app: &App, label: &str) -> El {
    text(label).font(type_::UI).color(app.look().c.muted_foreground)
}

fn laid_out(name: El, wide: bool, centred: bool, control: El) -> El {
    if !wide {
        return col().w_full().gap(6.0).child(name).child(control.w_full());
    }
    let name = name.w(LABEL_WIDTH);
    let name = if centred { name } else { name.pt(6.0) };
    let line = row().w_full().gap(12.0).child(name).child(control.grow(1.0).min_w(0.0));
    if centred {
        line.items_center()
    } else {
        line.items_start()
    }
}

/// How wide each picker's button was laid out, by its key: its list matches it.
#[derive(Default)]
struct Widths(HashMap<String, f32>);

/// A labelled dropdown over a fixed list. `key` names its menu too.
pub fn picker(
    app: &App,
    key: &str,
    label: &str,
    value: Option<&str>,
    placeholder: &str,
    items: &[ProviderChoice],
    wide: bool,
    on_pick: Pick,
) -> El {
    let look = app.look();
    let current = items.iter().find(|item| Some(item.id.as_str()) == value);
    let open = app.menu(key).is_some();
    let ink = match current {
        Some(_) => look.var("--secondary-foreground"),
        None => look.c.muted_foreground,
    };
    let style = TextStyle {
        size: 12.8,
        line_height: type_::line(12.8 * 1.5),
        ..type_::medium(type_::UI)
    };
    let said = current.map_or(placeholder, |item| &item.label);
    let shown = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .justify_between()
        .child(text(said).font(style).color(ink).truncate())
        .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.var("--secondary-foreground")));
    let (id, laid) = (key.to_string(), key.to_string());
    let trigger = Button::new(key)
        .name(format!("{label}: {said}"))
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .menu_open(open)
        .trailing(shown)
        .build(look)
        .on_layout(move |app: &mut App, [_, _, w, _]| {
            let widths = app.part_mut::<Widths>();
            widths.0.insert(laid.clone(), w);
        });
    let trigger = menu_trigger(trigger, move |app: &mut App, _: &mut Tx| {
        app.open_menu(id.clone(), At::Key(id.clone(), Side::Bottom));
    });
    // Stacked, React's `flex-1` gives the button its words' height instead of 28.
    let trigger = if wide { trigger } else { trigger.h(type_::line(21.2)) };

    if let Some(menu) = app.menu(key) {
        let entries = items.iter().map(|item| {
            let (id, on_pick) = (item.id.clone(), on_pick.clone());
            let entry = Item::new(item.label.clone()).on_select(move |app: &mut App, tx| on_pick(app, &id, tx));
            match Some(item.id.as_str()) == value {
                true => entry
                    .lead(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")))
                    .into(),
                false => entry.into(),
            }
        });
        let mut list = Menu::new(format!("{key}/list"), menu.at.clone(), entries.collect()).max_height(256.0);
        if let Some(width) = app.part::<Widths>().and_then(|w| w.0.get(key)) {
            list = list.width(width.max(128.0));
        }
        app.float(|layer| list.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    labelled(app, label, key, wide, trigger)
}

/// How to sign in, one radio a way: `None` where there is only the one.
/// `current` marks the method already in use, which a filled dot doesn't say.
pub fn method_choice(
    app: &App,
    key: &str,
    options: &[AuthOption],
    value: Option<&str>,
    current: Option<&str>,
    hints: bool,
    wide: bool,
    on_pick: Pick,
) -> Option<El> {
    if options.len() < 2 {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let rows = options.iter().enumerate().map(|(i, option)| {
        let on = Some(option.id.as_str()) == value;
        let dot = el().size(12.0, 12.0).radius(6.0).mt(4.0);
        let dot = if on {
            dot.border(4.0, c.foreground)
        } else {
            dot.border(1.0, c.border)
        };
        let mut name = option.label.clone();
        let mut quiet = Vec::new();
        if Some(option.id.as_str()) == current {
            name.push_str(" · in use");
            quiet.push(Span::new(option.label.len(), name.len()).color(c.muted_foreground));
        }
        let hint = option.hint.as_ref().filter(|_| hints);
        let words = col()
            .min_w(0.0)
            .shrink()
            .child(rich(name, quiet).font(type_::UI).color(c.foreground).wrap())
            .children(hint.map(|hint| text(hint.clone()).font(type_::UI).color(c.muted_foreground).wrap()));
        let (id, on_pick) = (option.id.clone(), on_pick.clone());
        let line = row()
            .key(format!("{key}/{}", option.id))
            .role("radio")
            .label(option.label.clone())
            .checked(on)
            .w_full()
            .items_start()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(radius::LG)
            .child(dot)
            .child(words)
            .on_press(move |app: &mut App, tx: &mut Tx| on_pick(app, &id, tx));
        let line = if on {
            line.fill(c.muted)
        } else {
            line.hover_fill(fade(c.muted, 0.5))
        };
        // The first thing in a dialog has the keyboard as it opens.
        let line = if i == 0 { line.autofocus() } else { line };
        focus_ring(look, line)
    });
    let group = col()
        .key(key.to_string())
        .role("radiogroup")
        .label("Sign-in method")
        .gap(4.0)
        .children(rows);
    Some(field(app, "Method", wide, false, group))
}

/// Finds a field's text. `None` once whoever held it has gone.
pub type TextAt = Rc<dyn for<'a> Fn(&'a mut App) -> Option<&'a mut TextEdit>>;

/// The key, masked. `focus` takes the keyboard as it comes up.
pub fn key_field(
    app: &App,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    wide: bool,
    focus: bool,
    at: TextAt,
    submit: Act,
) -> El {
    let text_key = format!("{key}/text");
    let label_for = text_key.clone();
    let input = kit::input(app.look(), key, edit, placeholder, |field| {
        let field = secret_field(&text_key, field)
            .label("API key")
            .secure()
            .on_edit_opt(move |app: &mut App| at(app))
            .on_submit(move |app: &mut App, tx| submit(app, tx));
        match focus {
            true => field.on_mount(move |_: &mut App, tx: &mut Tx| tx.focus_when_shown(text_key.clone(), true)),
            false => field,
        }
    });
    // As the picker's: stacked, the box is its line and its padding.
    let input = if wide { input } else { input.h(28.0) };
    labelled(app, "Key", &label_for, wide, input)
}

/// One sign-in's pick between the agent's own login and an API key, with the
/// provider and key the second asks for. No `method` is the login.
#[derive(Default)]
pub struct KeyPick {
    pub method: Option<AuthOption>,
    pub provider: Option<String>,
    pub key: TextEdit,
}

impl KeyPick {
    /// Whether it has what saving its key needs.
    pub fn ready(&self, choices: &SignInChoices) -> bool {
        self.method.is_some()
            && !self.key.text.trim().is_empty()
            && (choices.providers.is_empty() || self.provider.as_ref().is_some_and(|p| !p.is_empty()))
    }
}

/// Finds the pick a [`sign_in_choice`] edits.
pub type PickAt = Rc<dyn for<'a> Fn(&'a mut App) -> Option<&'a mut KeyPick>>;

/// The method choice of a dialog that signs an agent in: labels only, the login
/// first, then the key with its provider where the agent asks for one. `None`
/// where the login is the only way in. `changed` runs after a method or provider
/// is picked, `submit` on Enter in the key.
pub fn sign_in_choice(
    app: &App,
    key: &str,
    choices: &SignInChoices,
    pick: &KeyPick,
    at: PickAt,
    changed: Act,
    submit: Act,
) -> Option<El> {
    if choices.options.len() < 2 {
        return None;
    }
    let value = pick.method.as_ref().map_or(&choices.options[0].id, |m| &m.id);
    let (options, find, after) = (choices.options.clone(), at.clone(), changed.clone());
    let pick_method: Pick = Rc::new(move |app, id, tx| {
        let Some(pick) = find(app) else { return };
        pick.method = options.iter().find(|o| o.id == id && o.needs_key).cloned();
        after(app, tx);
    });
    let methods = method_choice(
        app,
        &format!("{key}/method"),
        &choices.options,
        Some(value),
        None,
        false,
        false,
        pick_method,
    );
    let mut form = col().w_full().gap(12.0).children(methods);
    if pick.method.is_none() {
        return Some(form);
    }
    if !choices.providers.is_empty() {
        let find = at.clone();
        let pick_provider: Pick = Rc::new(move |app, id, tx| {
            let Some(pick) = find(app) else { return };
            pick.provider = Some(id.to_string());
            changed(app, tx);
        });
        form = form.child(picker(
            app,
            &format!("{key}/provider"),
            "Provider",
            pick.provider.as_deref(),
            "Pick a provider",
            &choices.providers,
            false,
            pick_provider,
        ));
    }
    let text_at: TextAt = Rc::new(move |app| at(app).map(|pick| &mut pick.key));
    let key_key = format!("{key}/key");
    Some(form.child(key_field(
        app, &key_key, &pick.key, "API key", false, true, text_at, submit,
    )))
}

/// Each agent's ways in, once told. The list is this build's own, the same on
/// every machine, so it is asked of This Mac and kept.
#[derive(Default)]
struct Known(HashMap<Harness, SignInChoices>);

/// What [`want_choices`] was told of `harness`: nothing yet, or where the ask failed.
pub fn choices(app: &App, harness: Option<Harness>) -> SignInChoices {
    harness
        .and_then(|h| app.part::<Known>()?.0.get(&h))
        .cloned()
        .unwrap_or_default()
}

/// Asks for the ways into `harness`, unless they are known.
pub fn want_choices(app: &mut App, harness: Harness) {
    if !app.part_mut::<Known>().0.contains_key(&harness) {
        ask_choices(app, harness, |_, _, _| ());
    }
}

/// [`choices`] for a handler that must know before it goes on, at once where
/// they are known. None where the ask fails.
pub fn with_choices(
    app: &mut App,
    harness: Harness,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, SignInChoices, &mut Tx) + Send + 'static,
) {
    match app.part_mut::<Known>().0.get(&harness).cloned() {
        Some(known) => then(app, known, tx),
        None => ask_choices(app, harness, then),
    }
}

fn ask_choices(app: &mut App, harness: Harness, then: impl FnOnce(&mut App, SignInChoices, &mut Tx) + Send + 'static) {
    let args = json!({ "harness": harness });
    call(
        app,
        LOCAL,
        "agent_sign_in_choices",
        args,
        move |app, reply: Reply, tx| {
            let told = reply.ok().and_then(read::<SignInChoices>);
            if let Some(told) = &told {
                app.part_mut::<Known>().0.insert(harness, told.clone());
            }
            then(app, told.unwrap_or_default(), tx);
        },
    );
}
