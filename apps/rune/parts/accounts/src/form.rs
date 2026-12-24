//! Signing one credential in: which provider, and by what method. One form for
//! every agent; what differs is answered by the server. It takes the list's
//! place rather than a dialog's.

use std::rc::Rc;

use dray_core::harness::Harness;
use rune::{Autofill, El, TextEdit, Tx, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, input};
use ui_base::{App, type_};
use ui_settings_rows::{card, command_chip};
use ui_signin::method::{WIDE, field, key_field, labelled, method_choice, picker};
use ui_signin::{AgentAccounts, ProviderChoice};
use ui_vault::secret_form;

use crate::marks;
use crate::state::{self, CUSTOM_PROVIDER, Form, Tab};

const PAD: f32 = 12.0;
const NAME: &str = "form/provider-name";

fn form(app: &mut App) -> Option<&mut Form> {
    state::tab(app)?.form.as_mut()
}

/// What was typed in the provider's name, unless the form has closed since.
fn typed(app: &mut App) -> Option<&mut TextEdit> {
    form(app).map(|f| &mut f.typed)
}

fn typed_key(app: &mut App) -> Option<&mut TextEdit> {
    form(app).map(|f| &mut f.key)
}

pub fn view(app: &App, tab: &Tab, form: &Form, agent: &AgentAccounts) -> El {
    let look = app.look();
    let c = &look.c;
    let wide = form.width - 2.0 * PAD >= WIDE;
    let options = tab.options(app);
    let picked = form.picked(options);
    let needs_key = picked.is_some_and(|p| p.needs_key);
    let again = form.again(options);
    let verb = if again { "Reauthorize" } else { "Sign in to" };
    let mut out = col()
        .key("form")
        .role("form")
        .w_full()
        .gap(12.0)
        .padding(PAD)
        .on_layout(|app: &mut App, [_, _, width, _]| {
            if let Some(form) = self::form(app) {
                form.width = width;
            }
        })
        .child(
            row()
                .key("form/title")
                .gap(8.0)
                .items_center()
                .child(marks::agent(&agent.harness.wire_name(), None, 16.0, c.muted_foreground))
                .child(
                    text(format!("{verb} {}", agent.label))
                        .font(type_::medium(type_::UI))
                        .color(c.foreground),
                ),
        );

    let named = |label: &str, placeholder: &str| {
        let wire = |e: El| {
            e.label("Provider name")
                .autofill(Autofill::Off)
                .spellcheck(false)
                .on_edit_opt(typed)
                .on_input_change(|app: &mut App, _| state::read_options(app))
                .on_submit(|app: &mut App, _| state::submit_form(app))
        };
        let input = input(look, NAME, &form.typed, placeholder, wire);
        // As the key's: stacked, the box is its line and its padding.
        let input = if wide { input } else { input.h(28.0) };
        labelled(app, label, &format!("{NAME}/text"), wide, input).key("form/name-field")
    };

    if !agent.providers.is_empty() {
        // An agent that lists none of its own takes a name typed too: one it
        // gained after this build would be out of reach without it.
        let custom = ProviderChoice {
            id: CUSTOM_PROVIDER.into(),
            label: "Custom…".into(),
        };
        let items: Vec<_> = agent
            .providers
            .iter()
            .cloned()
            .chain(agent.provider_freeform.then_some(custom))
            .collect();
        let provider = picker(
            app,
            "form/provider",
            "Provider",
            form.provider.as_deref(),
            "Pick a provider",
            &items,
            wide,
            Rc::new(pick_provider),
        );
        out = out.child(provider.key("form/provider-field"));
        if form.custom(agent) {
            // Its `autoFocus` never shows in React: the closing menu hands focus
            // back to its button.
            out = out.child(named("Name", "as pi spells it — openrouter, moonshotai"));
        }
    }

    let methods = method_choice(
        app,
        "method",
        options,
        form.auth.as_deref(),
        form.current_auth.as_deref(),
        true,
        wide,
        Rc::new(|app, id, _| {
            if let Some(form) = self::form(app) {
                form.auth = Some(id.into());
            }
        }),
    );
    out = out.children(methods.map(|m| m.key("form/method-field")));

    if Form::name_only(agent) && needs_key {
        out = out.child(named(
            "Provider",
            &format!("as {} spells it — openrouter, vercel-ai-gateway", agent.label),
        ));
    }
    if needs_key {
        // Claude has no store of its own for a key: Dray's Vault holds it.
        let placeholder = if agent.harness == Harness::ClaudeCode {
            "Saved to Dray's Vault".to_string()
        } else {
            format!("Stored by {}, not by Dray", agent.label)
        };
        let key = key_field(
            app,
            "form/key",
            &form.key,
            &placeholder,
            wide,
            false,
            Rc::new(typed_key),
            Rc::new(|app, _| state::submit_form(app)),
        );
        out = out.child(key.key("form/key-field"));
        let save = Button::new("form/save")
            .label(if again { "Reauthorize" } else { "Save" })
            .variant(Variant::Secondary)
            .size(Size::Sm)
            .disabled(!form.ready(agent, options) || tab.busy(app))
            .build(look)
            .on_press(state::submit_form);
        let out = out.child(row().key("form/foot").w_full().justify_end().child(save));
        return card(look, [secret_form(app, out, &["form/key/text".into()])]);
    }

    // It ends at its own button: the sign-in happens over in the terminal, so
    // there is nothing here to save.
    let run =
        picked.map(|p| field(app, "Run", wide, false, run(app, form, p.command.as_deref())).key("form/run-field"));
    card(look, [out.children(run)])
}

fn pick_provider(app: &mut App, id: &str, _: &mut Tx) {
    if let Some(form) = form(app) {
        form.provider = Some(id.into());
    }
    state::read_options(app);
}

fn run(app: &App, form: &Form, command: Option<&str>) -> El {
    let look = app.look();
    let button = Button::new("form/run")
        .label("Run in Terminal")
        .icon(&lucide::SQUARE_TERMINAL)
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .disabled(form.running.is_some())
        .build(look)
        .on_press(state::run_form);
    let line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(
            command_chip(app, "form/command", command.unwrap_or_default())
                .w(0.0)
                .grow(1.0),
        )
        .child(button);
    let failed = form
        .run_failed
        .as_deref()
        .map(|why| text(why).font(type_::UI).color(look.c.destructive).wrap().pt(6.0));
    col().child(line).children(failed)
}
