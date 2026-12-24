//! Signing one credential in: which provider, and by what method. One form for
//! every agent; what differs is answered by the server. It takes the list's
//! place rather than a dialog's.

use rune::{Autofill, El, TextEdit, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, input};
use ui_base::{App, type_};
use ui_settings_rows::{card, command_chip};

use crate::data::{AgentAccounts, Provider, harness};
use crate::marks;
use crate::method::{Room, field, key_field, method_choice, picker};
use crate::state::{self, CUSTOM_PROVIDER, Form, Tab};

const PAD: f32 = 12.0;
const NAME: &str = "form/provider-name";

fn form(app: &mut App) -> Option<&mut Form> {
    state::tab(app)?.form.as_mut()
}

/// The text of a field of the form's, which may have closed since.
fn edit(of: fn(&mut Form) -> &mut TextEdit) -> impl for<'a> Fn(&'a mut App) -> Option<&'a mut TextEdit> + 'static {
    move |app| form(app).map(of)
}

pub fn view(app: &App, tab: &Tab, form: &Form, agent: &AgentAccounts) -> El {
    let look = app.look();
    let c = &look.c;
    let room = Room(form.width - 2.0 * PAD);
    let picked = form.picked();
    let needs_key = picked.is_some_and(|p| p.needs_key);
    let verb = if form.again() { "Reauthorize" } else { "Sign in to" };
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
                .child(marks::agent(&agent.harness, None, 16.0, c.muted_foreground))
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
                .on_edit_opt(edit(|f| &mut f.typed))
                .on_input_change(|app: &mut App, _| state::read_options(app))
                .on_submit(|app: &mut App, _| state::submit_form(app))
        };
        field(
            look,
            room,
            label,
            Some(format!("{NAME}/text")),
            true,
            input(look, NAME, &form.typed, placeholder, wire),
        )
    };

    if !agent.providers.is_empty() {
        // An agent that lists none of its own takes a name typed too: one it
        // gained after this build would be out of reach without it.
        let custom = Provider {
            id: CUSTOM_PROVIDER.into(),
            label: "Custom…".into(),
        };
        let items: Vec<_> = agent
            .providers
            .iter()
            .cloned()
            .chain(agent.provider_freeform.then_some(custom))
            .collect();
        out = out.child(picker(app, room, form.provider.as_deref(), &items, pick_provider));
        if form.custom(agent) {
            // Its `autoFocus` never shows in React: the closing menu hands focus
            // back to its button.
            out = out.child(named("Name", "as pi spells it — openrouter, moonshotai"));
        }
    }

    out = out.children(method_choice(
        look,
        room,
        &form.options,
        form.auth.as_deref(),
        form.current_auth.as_deref(),
        |app, id| {
            if let Some(form) = self::form(app) {
                form.auth = Some(id.into());
            }
        },
    ));

    if Form::name_only(agent) && needs_key {
        out = out.child(named(
            "Provider",
            &format!("as {} spells it — openrouter, vercel-ai-gateway", agent.label),
        ));
    }
    if needs_key {
        // Claude has no store of its own for a key: Dray's Vault holds it.
        let placeholder = if agent.harness == harness::CLAUDE_CODE {
            "Saved to Dray's Vault".to_string()
        } else {
            format!("Stored by {}, not by Dray", agent.label)
        };
        out = out.child(key_field(look, room, "form/key", &form.key, &placeholder, |e| {
            e.on_edit_opt(edit(|f| &mut f.key))
                .on_submit(|app: &mut App, _| state::submit_form(app))
        }));
        let save = Button::new("form/save")
            .label(if form.again() { "Reauthorize" } else { "Save" })
            .variant(Variant::Secondary)
            .size(Size::Sm)
            .disabled(!form.ready(agent) || tab.busy())
            .build(look)
            .on_press(state::submit_form);
        return card(
            look,
            [out.child(row().key("form/foot").w_full().justify_end().child(save))],
        );
    }

    // It ends at its own button: the sign-in happens over in the terminal, so
    // there is nothing here to save.
    let run = picked.map(|p| field(look, room, "Run", None, false, run(app, form, p.command.as_deref())));
    card(look, [out.children(run)])
}

fn pick_provider(app: &mut App, id: &str) {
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
