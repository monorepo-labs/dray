//! The tab's body: the switch, the bots, a section per agent, and GitHub.

use rune::{Cursor, El, Side, Tx, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, focus_ring, spinner, switch};
use ui_base::{App, faces, radius, type_};

use crate::data::{Account, AccountState, AgentAccounts, GH_LINUX_PAGE, MACHINE, gh_install, harness, missing_words};
use crate::machines::{self, LOCAL};
use crate::rows::{
    Dot, card, command_chip, heading_ink, line, notes, quiet, section, switch_words, tile, tile_of, words,
};
use crate::state::{self, Form, Gh, State, Tab};
use crate::{acp, failure, form, marks, picks};

pub fn view(app: &App, tab: &Tab) -> Vec<El> {
    let look = app.look();
    let page = tab.form.is_none() && !tab.only();
    let away = machines::asleep(app, &tab.server) || tab.wake.starting;
    let mut out = Vec::new();
    if page {
        out.push(auto_update(app));
        out.extend(auto_merge(app));
    }
    // Asleep or waking, "not connected" is no news: Start says it.
    out.extend(tab.error.as_deref().filter(|_| !away).map(|e| failure(app, e)));
    out.extend(
        tab.acp
            .error
            .as_deref()
            .filter(|_| tab.form.is_none())
            .map(|e| failure(app, e)),
    );
    out.extend(tab.wake.error.as_deref().map(|e| failure(app, e)));

    match (&tab.agents, tab.signing_in()) {
        _ if away => out.push(waking(app, tab)),
        // A spinner, not empty rows, which would claim nobody is signed in.
        (None, _) => out.push(waiting(app, "Loading accounts…")),
        (_, Some((form, agent))) => out.push(form::view(app, tab, form, agent)),
        (Some(agents), None) => {
            let shown = agents.iter().filter(|a| !tab.only() || a.installed);
            out.extend(shown.map(|a| agent_section(app, tab, a)));
        }
    }

    if page && !away {
        out.extend(acp::sections(app, tab));
    }
    if tab.form.is_none() && !away {
        out.extend(github(app, tab));
    }
    if page {
        let updates =
            format!("Updates reach the agents that are on, on this {MACHINE}. Off, you update each one yourself");
        out.push(notes(
            look,
            &[
                (
                    &lucide::TOGGLE_RIGHT,
                    "Switch an agent off to hide it from the model picker",
                ),
                (&lucide::DOWNLOAD, &updates),
            ],
        ));
    }
    out
}

/// One thing being waited for, where the rows will be.
fn waiting(app: &App, what: &str) -> El {
    let c = &app.look().c;
    row()
        .px(4.0)
        .py(16.0)
        .gap(8.0)
        .items_center()
        .child(spinner(14.0, c.muted_foreground))
        .child(text(what).font(type_::UI).color(c.muted_foreground))
}

fn waking(app: &App, tab: &Tab) -> El {
    if tab.wake.starting {
        return waiting(app, "Starting");
    }
    let start = Button::new("accounts/start")
        .label("Start")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(app.look())
        .on_press(state::wake);
    row().px(4.0).py(16.0).child(start)
}

fn auto_update(app: &App) -> El {
    let look = app.look();
    let on = picks::auto_update(app);
    let name = "Update agents automatically";
    let flip = move |app: &mut App| picks::set_auto_update(app, !on);
    let row = line(
        tile(look, &dray::DOWNLOAD, false, None),
        switch_words(look, name, None, flip),
    )
    .child(switch(look, "auto-update-agents", name, on).on_press(flip));
    card(look, vec![row])
}

/// Each bot's Auto merge switch, the one its chat's merge cards carry. Only
/// bots whose agent takes the permission.
fn auto_merge(app: &App) -> Option<El> {
    let look = app.look();
    let mut bots: Vec<_> = app.store.bots.iter().filter(|b| b.auto_merge.is_some()).collect();
    if bots.is_empty() {
        return None;
    }
    // Placed ones first, then the rest as listed.
    bots.sort_by_key(|b| b.order.map_or((true, 0), |at| (false, at)));
    let refused = &tab_state(app)?.merge_refused;
    let row = |bot: &&ui_base::dray_core::bots::Bot| {
        let avatar = bot.avatar.as_ref().map_or_else(
            || faces::Avatar::seeded(&bot.id),
            |a| faces::Avatar {
                shape: a.shape.clone(),
                hue: a.hue as f32,
                colour: a.colour.clone(),
            },
        );
        let face = faces::bot_face(look, &avatar, 16.0, faces::Mood::Idle);
        let on = bot.auto_merge == Some(true);
        let id = bot.id.clone();
        let flip = move |app: &mut App| state::set_auto_merge(app, &id, !on);
        line(
            tile_of(look, face),
            switch_words(look, &bot.name, refused.get(&bot.id).map(String::as_str), flip.clone()),
        )
        .child(switch(look, &format!("auto-merge/{}", bot.id), &bot.name, on).on_press(flip))
    };
    Some(section(
        look,
        "Auto merge",
        None,
        false,
        None,
        Some(card(look, bots.iter().map(row).collect())),
    ))
}

fn tab_state(app: &App) -> Option<&State> {
    app.part::<State>()
}

/// One agent. Its heading's switch is whether the picker offers it: off folds
/// the accounts away and keeps the heading, the only way back on.
fn agent_section(app: &App, tab: &Tab, agent: &AgentAccounts) -> El {
    let look = app.look();
    let enabled = picks::enabled(app);
    let on = tab.only() || enabled.contains(&agent.harness.as_str());
    let last = on && enabled.len() == 1;
    let toggle = (!tab.only()).then(|| {
        let why = match (last, on) {
            (true, _) => "At least one agent has to stay on",
            (_, true) => "Turn off to hide from the agent picker",
            _ => "Turn on to show in the agent picker",
        };
        let name = format!("Show {} in the agent picker", agent.label);
        let id = agent.harness.clone();
        let mut knob = switch(look, &format!("agent/{id}/on"), &name, on);
        knob = if last {
            knob.disabled(true).dim(0.5).cursor(Cursor::NotAllowed)
        } else {
            knob.on_press(move |app: &mut App| picks::set_enabled(app, &id, !on))
        };
        // The wrapper carries the tooltip: a disabled switch hears no pointer,
        // and the last one on is the one whose reason needs saying.
        row()
            .key(format!("agent/{}/why", agent.harness))
            .mr(4.0)
            .child(knob)
            .help(why)
    });
    let body = on.then(|| {
        if agent.installed {
            card(look, account_rows(app, tab, agent))
        } else {
            card(look, vec![missing(app, agent)])
        }
    });
    let mark = marks::agent(&agent.harness, None, 14.0, heading_ink(look, !on));
    section(look, &agent.label, Some(mark), !on, toggle, body)
}

fn account_rows(app: &App, tab: &Tab, agent: &AgentAccounts) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    for account in &agent.accounts {
        let of = agent.harness.clone();
        let about = account.clone();
        rows.push(account_row(app, tab, account, Some(&agent.harness), move |app| {
            set_confirming(app, None);
            state::start_form(app, state::form_for(&of, &about));
        }));
    }
    if agent.accounts.is_empty() {
        let why = agent.error.as_deref().unwrap_or("No account signed in");
        rows.push(nobody(app, &dray::USER, why));
    } else {
        rows.extend(agent.error.as_deref().map(|e| under_error(app, e)));
    }
    if harness::MANY_ACCOUNTS.contains(&agent.harness.as_str()) {
        rows.push(add_account(app, &agent.harness));
    }
    rows
}

/// A row that says only that something is not there.
fn nobody(app: &App, glyph: &'static rune::Icon, why: &str) -> El {
    let look = app.look();
    let why = text(why)
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .truncate()
        .grow(1.0)
        .min_w(0.0);
    line(tile(look, glyph, true, None), why)
}

/// A failure under the rows, lined up with their words.
fn under_error(app: &App, why: &str) -> El {
    quiet(app.look(), why)
        .color(app.look().c.destructive)
        .wrap()
        .padding(8.0)
        .pl(52.0)
}

/// One credential, and nothing but what is true of it. `harness` is `None` for
/// `gh`, which has nothing to sign out.
fn account_row(
    app: &App,
    tab: &Tab,
    account: &Account,
    harness: Option<&str>,
    change: impl Fn(&mut App) + Clone + 'static,
) -> El {
    let look = app.look();
    let signed_in = account.state == AccountState::LoggedIn;
    let id = format!(
        "{}:{}",
        harness.unwrap_or("github"),
        account.provider.as_deref().unwrap_or_default()
    );
    let glyph = if account.keyed() { &dray::KEY } else { &dray::USER };
    let dot = match account.state {
        AccountState::LoggedIn => Some(Dot::Good),
        AccountState::LoggedOut => None,
        AccountState::Unknown => Some(Dot::Unsure),
    };
    let row = line(
        tile(look, glyph, !signed_in, dot),
        words(look, &account.label, !signed_in, account.subtext().as_deref()),
    );
    let busy = tab.busy();
    if tab.confirming.as_ref() == Some(&id) {
        let (of, provider) = (harness.unwrap_or_default().to_string(), account.provider.clone());
        return row.child(crate::rows::cancel_or_confirm(
            look,
            &format!("account/{id}/out"),
            "Sign out?",
            "Sign out",
            busy,
            |app, _| set_confirming(app, None),
            move |app, _| {
                set_confirming(app, None);
                state::sign_out(app, &of, provider.as_deref());
            },
        ));
    }
    // An extension's provider: its sign-in is the extension's, so every button
    // here would end in the agent saying it never heard of the provider.
    if account.signs_in_elsewhere {
        return row;
    }
    if !signed_in {
        let button = Button::new(format!("account/{id}/in"))
            .label("Sign in")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .disabled(busy)
            .build(look);
        return row.child(button.on_press(change));
    }
    row.child(options(app, account, &id, busy, change))
}

fn set_confirming(app: &mut App, id: Option<String>) {
    if let Some(tab) = state::tab(app) {
        tab.confirming = id;
    }
}

fn options(app: &App, account: &Account, id: &str, busy: bool, change: impl Fn(&mut App) + Clone + 'static) -> El {
    let look = app.look();
    let key = format!("account/{id}/more");
    let open = app.menu(&key).is_some();
    let at = key.clone();
    let button = Button::new(&key)
        .name(format!("{} options", account.label))
        .icon(&lucide::ELLIPSIS)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(busy)
        .menu_open(open)
        .build(look)
        .on_press(move |app: &mut App| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)));
    if open {
        let word = if account.can_change_method {
            "Change sign-in method"
        } else {
            "Reauthorize"
        };
        let mut entries = vec![
            Item::new(word)
                .on_select(move |app: &mut App, _: &mut Tx| change(app))
                .into(),
        ];
        // Left out where the CLI cannot sign out without a terminal.
        if account.can_sign_out {
            let id = id.to_string();
            let ask = move |app: &mut App, _: &mut Tx| set_confirming(app, Some(id.clone()));
            entries.push(Item::new("Sign out").danger().on_select(ask).into());
        }
        let menu = Menu::new(format!("{key}/menu"), At::Key(key, Side::Bottom), entries)
            .width(192.0)
            .align_end();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    button
}

fn add_account(app: &App, harness: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let of = harness.to_string();
    let plus = icon(&lucide::PLUS, 16.0)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let words = text("Add an account")
        .font(type_::UI)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let row = line(row().size(32.0, 32.0).center().child(plus), words)
        .key(format!("agent/{harness}/add"))
        .role("button")
        .label("Add an account")
        .corners([0.0, 0.0, radius::XL, radius::XL])
        .hover_group()
        .hover_fill(c.veil_raised)
        .cursor(Cursor::Pointer);
    focus_ring(look, row).on_press(move |app: &mut App| {
        state::start_form(app, Form::new(&of, None, None, false));
    })
}

/// An agent with no CLI behind it: a row about the machine, not an account.
fn missing(app: &App, agent: &AgentAccounts) -> El {
    let look = app.look();
    let state = tab_state(app);
    let known = state.and_then(|s| s.available(&agent.harness));
    let key = format!("agent/{}/install", agent.harness);
    let copied = state.is_some_and(|s| s.copied(&key));
    let mut row = line(
        tile(look, &dray::DOWNLOAD, true, None),
        words(look, missing_words(known.map(|a| a.reason.as_str())), true, None),
    );
    if let Some(command) = known.and_then(|a| a.install_command.clone()).filter(|c| !c.is_empty()) {
        let copy = Button::new(&key)
            .label(if copied { "Copied" } else { "Copy install" })
            .icon(if copied { &lucide::CHECK } else { &lucide::COPY })
            .variant(Variant::Secondary)
            .size(Size::Sm)
            .build(look);
        row = row.child(copy.on_press(move |app: &mut App, tx: &mut Tx| state::copy(app, tx, &key, &command)));
    }
    let docs = known.and_then(|a| a.docs_url.clone()).filter(|u| !u.is_empty());
    row.children(docs.map(|url| guide(app, &format!("agent/{}/guide", agent.harness), url)))
}

/// A button to a page in the reader's own browser.
fn guide(app: &App, key: &str, url: String) -> El {
    Button::new(key)
        .label("Guide")
        .icon(&lucide::EXTERNAL_LINK)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(app.look())
        .on_press(move |_: &mut App, tx: &mut Tx| {
            if let Err(e) = tx.open_url(&url) {
                log::warn!("could not open the guide: {e:?}");
            }
        })
}

fn github(app: &App, tab: &Tab) -> Option<El> {
    let look = app.look();
    let github = &tab.github;
    let shown = match &github.account {
        None => false,
        Some(Gh::Missing) => !tab.only(),
        Some(Gh::Account(_)) => true,
    };
    if !shown && github.error.is_none() {
        return None;
    }
    let mut rows = Vec::new();
    match &github.account {
        Some(Gh::Account(account)) => rows.push(account_row(app, tab, account, None, state::sign_in_github)),
        Some(Gh::Missing) => {
            let here = tab.server == LOCAL;
            let why = if here {
                "The GitHub CLI is not installed."
            } else {
                "The GitHub CLI is not installed on this server."
            };
            let cure = here.then(|| match gh_install() {
                // Its own full width, as React's: `w-full shrink-0` on the chip.
                Some(command) => command_chip(app, "github/install", command).w_full(),
                None => guide(app, "github/guide", GH_LINUX_PAGE.into()),
            });
            rows.push(nobody(app, &dray::DOWNLOAD, why).children(cure));
        }
        None => {}
    }
    rows.extend(github.error.as_deref().map(|e| under_error(app, e)));
    let mark = icon(&dray::GIT_HUB, 14.0).color(heading_ink(look, false));
    Some(section(look, "GitHub", Some(mark), false, None, Some(card(look, rows))))
}
