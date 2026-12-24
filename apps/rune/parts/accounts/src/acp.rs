//! `AcpAgents.tsx` and `AddAgentMenu.tsx`: agents added over ACP, from the
//! registry or by a command of the reader's own.

use rune::{Autofill, El, Side, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, Entry, Item, Menu, Size, Variant, input, spinner, switch};
use ui_base::{App, type_};

use crate::data::Availability;
use crate::rows::{card, heading_ink, label, line, section, tile, words};
use crate::state::{self, State, Tab};
use crate::{marks, picks};

const MENU: &str = "accounts/add-agent";
const COMMAND: &str = "custom-agent/command";

/// Add agent, with its menu and the dialog the menu's first item opens.
pub fn add_menu(app: &App, tab: &Tab) -> El {
    let look = app.look();
    let c = &look.c;
    let open = app.menu(MENU).is_some();
    let button = Button::new(MENU)
        .label("Add agent")
        .lead(if tab.acp.adding {
            spinner(14.0, c.foreground)
        } else {
            icon(&lucide::PLUS, 14.0).color(c.foreground)
        })
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .disabled(tab.acp.adding)
        .menu_open(open)
        .build(look)
        .on_press(|app: &mut App| {
            app.open_menu(MENU, At::Key(MENU.into(), Side::Bottom));
            state::read_registry(app);
        });
    if open {
        let menu = Menu::new(
            "accounts/add-agent-menu",
            At::Key(MENU.into(), Side::Bottom),
            entries(app, tab),
        )
        .width(200.0)
        .max_height(384.0)
        .align_end()
        .gap(8.0)
        .wrap()
        .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    if tab.acp.dialog {
        dialog(app, tab);
    }
    button
}

fn entries(app: &App, tab: &Tab) -> Vec<Entry<App>> {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let quiet = |s: &str, ink| text(s).font(type_::XS).color(ink);
    let mut out = vec![
        Item::new("Add custom")
            .icon(&lucide::SQUARE_TERMINAL)
            .on_select(open_dialog)
            .into(),
        Entry::Separator,
        Entry::Custom(row().px(6.0).py(4.0).child(quiet("ACP registry", c.muted_foreground))),
    ];
    if let Some(why) = &tab.acp.registry_error {
        out.push(Entry::Custom(
            row().px(8.0).py(4.0).child(quiet(why, c.destructive).wrap().shrink()),
        ));
    } else if tab.registry().is_none() {
        let waiting = row().h(32.0).px(8.0).items_center();
        out.push(Entry::Custom(waiting.child(spinner(14.0, c.muted_foreground))));
    }
    let there = |id: &str| {
        let state = app.part::<State>();
        state.is_some_and(|s| s.added().any(|a| a.harness.strip_prefix("acp:") == Some(id)))
    };
    for agent in tab.registry().into_iter().flatten().filter(|a| !there(&a.id)) {
        let id = agent.id.clone();
        out.push(
            Item::new(&agent.label)
                .lead(marks::registry(&agent.label, agent.icon.as_deref(), ink))
                .on_select(move |app: &mut App, _: &mut Tx| state::add_registry_agent(app, &id))
                .into(),
        );
    }
    out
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
    let label = label(look, "Command", |_, tx| tx.focus(format!("{COMMAND}/text"), false))
        .color(look.var("--popover-foreground"));
    let field = col()
        .w_full()
        .gap(8.0)
        .child(label)
        .child(input(look, COMMAND, &acp.command, "omp acp", wire));
    let mut add = Button::new("custom-agent/add")
        .label("Add")
        .disabled(acp.command.text.trim().is_empty() || acp.saving);
    if acp.saving {
        add = add.lead(spinner(14.0, look.c.button_primary_foreground));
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
    let on = picks::added_on(app, harness);
    let removing = tab.acp.removing.contains(harness);
    let info = agent.acp.as_ref();
    let gone = harness.clone();
    let remove = Button::new(format!("agent/{harness}/remove"))
        .name(format!("Remove {}", agent.label))
        .lead(if removing {
            spinner(14.0, heading_ink(look, !on))
        } else {
            // The heading's own ink until it is pointed at.
            icon(&lucide::TRASH2, 14.0)
                .color(heading_ink(look, !on))
                .group_color(look.c.foreground)
        })
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(removing)
        .build(look)
        .on_press(move |app: &mut App| state::remove_agent(app, &gone));
    let remove = if removing { remove } else { remove.help("Remove") };
    let name = format!("Show {} in the agent picker", agent.label);
    let id = harness.clone();
    let knob = switch(look, &format!("agent/{harness}/on"), &name, on)
        .on_press(move |app: &mut App| picks::set_enabled(app, &id, !on));
    let action = row().mr(4.0).gap(4.0).items_center().child(remove).child(knob);
    let mark = marks::agent(
        harness,
        Some((&agent.label, info.and_then(|i| i.icon.as_deref()))),
        14.0,
        heading_ink(look, !on),
    );
    let body = on.then(|| {
        let title = info
            .and_then(|i| {
                i.command
                    .clone()
                    .or_else(|| Some(format!("Version {}", i.version.as_ref()?)))
            })
            .unwrap_or_else(|| agent.label.clone());
        let missing = !agent.available;
        card(
            look,
            vec![line(
                tile(look, &lucide::SQUARE_TERMINAL, missing, None),
                words(look, &title, missing, missing.then_some("Not found")),
            )],
        )
    });
    section(look, &agent.label, Some(mark), !on, Some(action), body)
}
