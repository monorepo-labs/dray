//! The choice between an agent's own login and an API key, for a dialog that
//! signs one in (`SignInMethod.tsx`).

use rune::{Cursor, El, Side, TextEdit, Tx, col, el, icon, row, text};
use serde::Deserialize;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Look, Menu, Size, Variant, grow, input, menu_trigger};
use ui_base::{App, fade, radius, type_};
use ui_vault::secret_field;

/// Every way in a sign-in offers, the agent's own login first.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Choices {
    pub options: Vec<AuthOption>,
    #[serde(default)]
    pub providers: Vec<Provider>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthOption {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub needs_key: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Provider {
    pub id: String,
    pub label: String,
}

/// What is picked. No `method` is the agent's own login.
#[derive(Default)]
pub struct Pick {
    pub method: Option<AuthOption>,
    pub provider: Option<String>,
    pub key: TextEdit,
}

/// Whether `pick` has what saving its key needs.
pub fn key_ready(choices: &Choices, pick: &Pick) -> bool {
    pick.method.is_some()
        && !pick.key.text.trim().is_empty()
        && (choices.providers.is_empty() || pick.provider.is_some())
}

/// A form row of a narrow dialog: the label over its control.
fn field(look: &Look, label: &str, control: El) -> El {
    let label = text(label).font(type_::UI).color(look.c.muted_foreground);
    col().w_full().gap(6.0).child(label).child(control)
}

const MENU: &str = "sign-in/provider";

/// The method and what it asks for. Nothing where the login is the only way
/// in. `at` finds the pick in the app, which may have gone with its dialog.
pub fn choice(
    app: &App,
    choices: &Choices,
    pick: &Pick,
    at: fn(&mut App) -> Option<&mut Pick>,
    on_method: fn(&mut App, Option<AuthOption>, &mut Tx),
    on_save: fn(&mut App, &mut Tx),
) -> Option<El> {
    let first = choices.options.first().filter(|_| choices.options.len() > 1)?;
    let look = app.look();
    let value = pick.method.as_ref().map_or(&first.id, |m| &m.id);
    let options = choices.options.iter().map(|option| {
        let picked = option.clone();
        let radio = radio(look, option, option.id == *value);
        // What a dialog opening on it focuses, as Radix does its first control.
        let radio = if option.id == first.id {
            radio.autofocus()
        } else {
            radio
        };
        radio.on_press(move |app: &mut App, tx: &mut Tx| {
            on_method(app, Some(picked.clone()).filter(|o| o.needs_key), tx)
        })
    });
    let options = col()
        .w_full()
        .gap(4.0)
        .role("radiogroup")
        .label("Sign-in method")
        .children(options);
    let mut form = col().w_full().gap(12.0).child(field(look, "Method", options));
    if pick.method.is_none() {
        return Some(form);
    }
    if !choices.providers.is_empty() {
        form = form.child(field(look, "Provider", provider(app, choices, pick, at)));
    }
    let key = input(look, "sign-in/key", &pick.key, "API key", |field| {
        secret_field("sign-in/key/text", field)
            .secure()
            .autofocus()
            .on_edit_opt(move |app: &mut App| at(app).map(|p| &mut p.key))
            .on_submit(on_save)
    });
    Some(form.child(field(look, "Key", key.w_full().h(28.0))))
}

fn radio(look: &Look, option: &AuthOption, on: bool) -> El {
    let c = &look.c;
    let dot = el()
        .mt(4.0)
        .size(12.0, 12.0)
        .radius(6.0)
        .border(if on { 4.0 } else { 1.0 }, if on { c.foreground } else { c.border });
    let row = row()
        .key(format!("sign-in/method/{}", option.id))
        .role("radio")
        .label(option.label.clone())
        .checked(on)
        .w_full()
        .gap(8.0)
        .px(8.0)
        .py(6.0)
        .items_start()
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .child(dot)
        .child(
            text(option.label.clone())
                .font(type_::UI)
                .color(c.foreground)
                .wrap()
                .shrink(),
        );
    if on {
        row.fill(c.muted)
    } else {
        row.hover_fill(fade(c.muted, 0.5))
    }
}

fn provider(app: &App, choices: &Choices, pick: &Pick, at: fn(&mut App) -> Option<&mut Pick>) -> El {
    let look = app.look();
    let current = choices.providers.iter().find(|p| Some(&p.id) == pick.provider.as_ref());
    let says = current.map_or("Pick a provider", |p| &p.label);
    let mut button = Button::new(MENU)
        .name("Provider")
        .variant(Variant::Secondary)
        .size(Size::Sm);
    button = match current {
        Some(p) => button.label(p.label.clone()).name(format!("Provider: {}", p.label)),
        // The size of a small button's own words, in the quiet ink.
        None => button.leading(
            text(says)
                .font(rune::TextStyle {
                    size: 12.8,
                    line_height: 20.0,
                    ..type_::medium(type_::UI)
                })
                .color(look.c.muted_foreground),
        ),
    };
    let button = button
        .trailing(
            row()
                .grow(1.0)
                .child(grow())
                .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.var("--secondary-foreground"))),
        )
        .menu_open(app.menu(MENU).is_some())
        .build(look)
        .w_full()
        // React's `flex-1` in a column takes the height to its content's.
        .h(21.2);
    let button = menu_trigger(button, |app: &mut App, _| {
        app.open_menu(MENU, At::Key(MENU.into(), Side::Bottom))
    });
    if let Some(open) = app.menu(MENU) {
        let items = choices.providers.iter().map(|p| {
            let id = p.id.clone();
            let mut item = Item::new(p.label.clone());
            if Some(&p.id) == pick.provider.as_ref() {
                item = item.lead(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")));
            }
            let item = item.on_select(move |app: &mut App, _: &mut Tx| {
                if let Some(pick) = at(app) {
                    pick.provider = Some(id.clone());
                }
            });
            item.into()
        });
        // As wide as the field: a 400px dialog inside its padding and border.
        let menu = Menu::new(MENU, open.at.clone(), items.collect())
            .width(358.0)
            .max_height(256.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_ready_with_its_provider_where_the_agent_asks_for_one() {
        let option = AuthOption {
            id: "key".into(),
            label: "API key".into(),
            needs_key: true,
        };
        let mut choices = Choices::default();
        let mut pick = Pick::default();
        assert!(!key_ready(&choices, &pick));
        pick.key = TextEdit::new("  ");
        pick.method = Some(option);
        assert!(!key_ready(&choices, &pick));
        pick.key = TextEdit::new("sk-1");
        assert!(key_ready(&choices, &pick));
        choices.providers.push(Provider {
            id: "openai".into(),
            label: "OpenAI".into(),
        });
        assert!(!key_ready(&choices, &pick));
        pick.provider = Some("openai".into());
        assert!(key_ready(&choices, &pick));
    }
}
