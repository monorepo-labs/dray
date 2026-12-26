//! `AcpAgents.tsx` and `AddAgentMenu.tsx`: agents added over ACP, from the
//! registry or by a command of the reader's own.

use dray_core::harness::Harness;
use rune::{Autofill, Cursor, El, Side, Tx, col, icon, row, text};
use ui_base::agents::{agent_off, set_agent_enabled};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, Entry, Item, Menu, Size, Variant, input, spinner, switch};
use ui_base::{App, json, type_};
use ui_settings_rows::{CardRow, IconTile, Section, card};

use crate::data::Availability;
use crate::state::{self, State, Tab};
use crate::{marks, opens};

const MENU: &str = "accounts/add-agent";
const COMMAND: &str = "custom-agent/command";

/// Add agent, with its menu and the dialog the menu's first item opens.
pub fn add_menu(app: &App, tab: &Tab) -> El {
    let look = app.look();
    let c = &look.c;
    let open = app.menu(MENU).is_some();
    let button = Button::new(MENU)
        .label("Add agent")
        .leading(if tab.acp.adding {
            spinner(14.0, c.foreground)
        } else {
            icon(&lucide::PLUS, 14.0).color(c.foreground)
        })
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .disabled(tab.acp.adding)
        .menu_open(open)
        .build(look);
    if open {
        let menu = Menu::new(
            "accounts/add-agent-menu",
            At::Key(MENU.into(), Side::Bottom),
            entries(app, tab),
        )
        .width(200.0)
        .max_height(384.0)
        .align_end()
        .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    if tab.acp.dialog {
        dialog(app, tab);
    }
    opens(button, MENU, state::read_registry)
}

fn entries(app: &App, tab: &Tab) -> Vec<Entry<App>> {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let quiet = |s: &str, ink| text(s).font(type_::XS).color(ink);
    let mut out = vec![
        Item::new("Add custom")
            .lead(spaced(icon(&lucide::SQUARE_TERMINAL, 16.0).color(ink)))
            .on_select(open_dialog)
            .into(),
        Entry::Separator,
        Entry::El(row().px(6.0).py(4.0).child(quiet("ACP registry", c.muted_foreground))),
    ];
    if let Some(why) = &tab.acp.registry_error {
        out.push(Entry::El(
            row().px(8.0).py(4.0).child(quiet(why, c.destructive).wrap().shrink()),
        ));
    } else if tab.registry().is_none() {
        let waiting = row().h(32.0).px(8.0).items_center();
        out.push(Entry::El(waiting.child(spinner(14.0, c.muted_foreground))));
    }
    let there = |id: &str| {
        let state = app.part::<State>();
        state.is_some_and(|s| s.added().any(|a| a.harness.strip_prefix("acp:") == Some(id)))
    };
    for agent in tab.registry().into_iter().flatten().filter(|a| !there(&a.id)) {
        let id = agent.id.clone();
        out.push(
            Item::new(&agent.label)
                .lead(spaced(marks::registry(&agent.label, agent.icon.as_deref(), ink)))
                .on_select(move |app: &mut App, _: &mut Tx| state::add_registry_agent(app, &id))
                .into(),
        );
    }
    out
}

/// These rows are `gap-2` where a menu's are `gap-1.5`.
fn spaced(mark: El) -> El {
    mark.mr(2.0)
}

fn open_dialog(app: &mut App, tx: &mut Tx) {
    if let Some(tab) = state::tab(app) {
        tab.acp.dialog = true;
        tx.focus_when_shown(format!("{COMMAND}/text"), false);
    }
}

fn close_dialog(app: &mut App, _: &mut Tx) {
    if let Some(tab) = state::tab(app) {
        tab.acp.dialog = false;
    }
}

fn dialog(app: &App, tab: &Tab) {
    let look = app.look();
    let acp = &tab.acp;
    let wire = |e: El| {
        e.label("Command")
            .autofill(Autofill::Off)
            .spellcheck(false)
            .on_edit_opt(|app: &mut App| state::tab(app).map(|t| &mut t.acp.command))
            .on_submit(|app: &mut App, _| state::add_custom_agent(app))
    };
    // A `<label>`: its word goes to the field, which says the same itself, so
    // the keyboard skips this one.
    let label = text("Command")
        .font(type_::medium(type_::UI))
        .color(look.var("--popover-foreground"))
        .cursor(Cursor::Default)
        .focusable(false)
        .on_press(|_: &mut App, tx: &mut Tx| tx.focus(format!("{COMMAND}/text"), false));
    let field = col()
        .w_full()
        .gap(8.0)
        .child(label)
        .child(input(look, COMMAND, &acp.command, "omp acp", wire));
    let mut add = Button::new("custom-agent/add")
        .label("Add")
        .disabled(acp.command.text.trim().is_empty() || acp.saving);
    if acp.saving {
        add = add.leading(spinner(14.0, look.c.button_primary_foreground));
    }
    let cancel = Button::new("custom-agent/cancel")
        .label("Cancel")
        .variant(Variant::Outline)
        .build(look)
        .on_press(close_dialog);
    let dialog = Dialog::new("custom-agent", "Add custom agent")
        .child(field)
        .footer([cancel, add.build(look).on_press(state::add_custom_agent)]);
    app.float(|layer| dialog.build(look, layer, close_dialog));
}

/// One section per added agent: its switch in the picker, what runs, and Remove.
pub fn sections(app: &App, tab: &Tab) -> Vec<El> {
    let added = app.part::<State>().into_iter().flat_map(State::added);
    added.map(|agent| agent_section(app, tab, agent)).collect()
}

fn agent_section(app: &App, tab: &Tab, agent: &Availability) -> El {
    let look = app.look();
    let harness = &agent.harness;
    let known = serde_json::from_value::<Harness>(json!(harness)).ok();
    let on = known.is_none_or(|agent| !agent_off(app, agent));
    let removing = tab.acp.removing.contains(harness);
    let info = agent.acp.as_ref();
    let gone = harness.clone();
    let remove = Button::new(format!("agent/{harness}/remove"))
        .name(format!("Remove {}", agent.label))
        .leading(if removing {
            spinner(14.0, marks::in_heading(look, !on))
        } else {
            // The heading's own ink until it is pointed at.
            icon(&lucide::TRASH2, 14.0)
                .color(marks::in_heading(look, !on))
                .group_color(look.c.foreground)
        })
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(removing)
        .build(look)
        .on_press(move |app: &mut App| state::remove_agent(app, &gone));
    let remove = if removing { remove } else { remove.help("Remove") };
    let name = format!("Show {} in the agent picker", agent.label);
    let flip = move |app: &mut App| known.into_iter().for_each(|agent| set_agent_enabled(app, agent, !on));
    let knob = switch(look, &format!("agent/{harness}/on"), &name, on).on_press(flip);
    let action = row().mr(4.0).gap(4.0).items_center().child(remove).child(knob);
    let mark = marks::agent(
        harness,
        Some((&agent.label, info.and_then(|i| i.icon.as_deref()))),
        14.0,
        marks::in_heading(look, !on),
    );
    let runs = || {
        let title = info
            .and_then(|i| {
                i.command
                    .clone()
                    .or_else(|| Some(format!("Version {}", i.version.as_ref()?)))
            })
            .unwrap_or_else(|| agent.label.clone());
        let missing = !agent.available;
        let row = CardRow::new(title)
            .icon(IconTile::new(&lucide::SQUARE_TERMINAL).dim(missing).build(look))
            .dim(missing);
        if missing { row.detail("Not found") } else { row }.build(look)
    };
    Section::new(agent.label.as_str())
        .icon(mark)
        .action(action)
        .dim(!on)
        .children(on.then(|| card(look, [runs()])))
        .build(look)
        .key(format!("agent/{harness}"))
}
