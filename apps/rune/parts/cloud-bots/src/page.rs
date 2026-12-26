//! Settings › Cloud while Cloud is for bots alone (`CloudBotsSettings.tsx`):
//! the plan, its hours and more of them, and who the bots' machine is signed
//! in as. Paid with no bot on Cloud yet, the steps lead instead of the machine.

use rune::{El, Side, col, el, icon, row, text};
use ui_base::cloud::{
    BotsHours, BotsPlan, CloudBots, CloudBotsState, SIGN_IN_AGENTS, Server, ServerStatus, SignInAgent,
};
use ui_base::kit::{At, Item, Look, Menu, Variant, menu_trigger, spinner};
use ui_base::{Action, App, icons, type_};

use crate::agents::{MORE, more_on};
use crate::marks::mark;
use crate::rows::{button, failure, sized};
use crate::state::{self, Body, CloudTab, Page, Signs};
use crate::words::{hours_of, short_date, usd};
use crate::{glyphs, intro, rows, setup, signin};
use icons::{dray, lucide};
use ui_settings_rows::{CardRow, IconTile, Section, Words, card};

/// What every machine sold is, said wherever one is named.
pub const SPECS: &str = "2 vCPU · 4 GB · 20 GB";

pub const HOURS_MENU: &str = "cloud/hours";
pub const ADD_MENU: &str = "cloud/add-agent";

/// The tab's body, one gap apart as the page lays its sections out.
pub fn draw(app: &App) -> El {
    let sections = app
        .part::<CloudTab>()
        .and_then(|tab| Some(sections(app, tab.page.as_ref()?)))
        .unwrap_or_default();
    col()
        .key("cloud-bots")
        .w_full()
        .gap(16.0)
        .on_mount(|app: &mut App, _| state::opened(app))
        .on_unmount(|app: &mut App, _| state::closed(app))
        .children(sections)
}

fn sections(app: &App, page: &Page) -> Vec<El> {
    let look = app.look();
    let CloudBotsState { bots, error } = app.cloud.cloud_bots();
    if state::signed_out(error.as_deref()) {
        return vec![signed_out(look)];
    }
    let Some(account) = &bots else {
        return error.iter().map(|e| failed(look, e)).collect();
    };
    let machine = state::machine(app);
    let machine = machine.as_ref();
    let mut out = Vec::new();
    if let Body::Setup(steps) = &page.body {
        out.push(setup::draw(app, machine, steps).key("cloud/setup"));
    }
    match &account.plan {
        None => {
            out.extend(intro::draw(app, account, page.plan.busy));
            out.extend(failure(look, page.plan.error.as_ref()));
        }
        Some(plan) => {
            out.push(plan_section(look, account, plan, page.plan.error.as_ref()).key("cloud/plan"));
            out.push(hours_section(app, account, page.hours_error.as_ref()).key("cloud/extra-hours"));
        }
    }
    if let (Body::Machine(signs), Some(machine)) = (&page.body, machine) {
        out.push(machine_section(app, machine, signs).key("cloud/machine"));
    }
    signin::draw(app);
    out
}

fn signed_out(look: &Look) -> El {
    let ask = button("cloud/sign-in", "Sign in", Variant::Default)
        .build(look)
        .on_press(|app: &mut App, tx: &mut rune::Tx| app.act(Action::SignIn, tx));
    let row = CardRow::new("Signed out")
        .icon(IconTile::new(&dray::CLOUD).dim(true).build(look))
        .dim(true)
        .child(ask);
    card(look, [row.build(look)])
}

fn failed(look: &Look, error: &str) -> El {
    let retry = button("cloud/retry", "Retry", Variant::Outline)
        .build(look)
        .on_press(|app: &mut App| state::retry(app));
    row()
        .w_full()
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(rows::failed(look, error).grow(1.0).min_w(0.0))
        .child(retry)
}

fn plan_section(look: &Look, account: &CloudBots, plan: &BotsPlan, error: Option<&String>) -> El {
    let c = &look.c;
    let ends = if plan.ends { "Ends" } else { "Renews" };
    let manage = button("cloud/manage", "Manage", Variant::Outline)
        .trailing(icon(&lucide::ARROW_UP_RIGHT, 14.0).color(c.muted_foreground))
        .build(look)
        .on_press(|app: &mut App| state::manage(app));
    let title = format!("{} · {} a month", plan.name, usd(account.price_cents));
    let row = CardRow::new(title)
        .icon(IconTile::new(&dray::CLOUD).build(look))
        .detail(format!("{ends} {}", short_date(&plan.period_end)))
        .child(manage)
        .build(look);
    let rows = [Some(row), account.hours.as_ref().map(|h| usage(look, h))];
    let card = card(look, rows.into_iter().flatten());
    Section::new("Plan")
        .child(card)
        .children(failure(look, error))
        .build(look)
}

/// Hours used of the plan's, and a bar of the same.
fn usage(look: &Look, hours: &BotsHours) -> El {
    let c = &look.c;
    let used = rune::TextStyle {
        tracking: -0.02 * 24.0,
        ..sized(24.0, type_::XXL_LINE, 600.0)
    };
    let share = (hours.used / hours.included.max(1.0)).clamp(0.0, 1.0) as f32;
    let words = row()
        .gap(4.0)
        .items_baseline()
        .child(text(hours_of(hours.used)).font(used).color(c.foreground))
        .child(
            text(format!("/ {}", hours_of(hours.included)))
                .font(type_::UI)
                .color(c.muted_foreground),
        );
    let bar = row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(ui_base::fade(c.foreground, 0.1))
        .child(el().w_frac(share).h(6.0).radius(3.0).fill(c.foreground));
    col().w_full().padding(12.0).gap(8.0).child(words).child(bar)
}

/// Hours past the plan's, bought as credit and spent at the machine's rate.
fn hours_section(app: &App, account: &CloudBots, error: Option<&String>) -> El {
    let look = app.look();
    let c = &look.c;
    let extra = account.hours.as_ref().map_or(0.0, |h| h.extra);
    let buy = button("cloud/buy-hours", "Buy hours", Variant::Default)
        .trailing(icon(&glyphs::CHEVRON_DOWN, 14.0).color(c.button_primary_foreground))
        .disabled(!account.payments)
        .menu_open(app.menu(HOURS_MENU).is_some())
        .build(look);
    let buy = menu_trigger(buy, |app: &mut App, _| {
        app.open_menu(HOURS_MENU, At::Key("cloud/buy-hours".into(), Side::Bottom))
    });
    if let Some(open) = app.menu(HOURS_MENU) {
        let item = |&dollars: &f64| {
            let hours = hours_of(dollars * 100.0 / account.cents_per_hour);
            Item::new(hours)
                .note(format!("${dollars}"))
                .on_select(move |app: &mut App, _| state::buy_hours(app, dollars))
                .into()
        };
        let entries = account.credit_dollars.iter().map(item).collect();
        let menu = Menu::new(HOURS_MENU, open.at.clone(), entries).width(176.0);
        float(app, menu);
    }
    let row = CardRow::new(hours_of(extra))
        .icon(IconTile::new(&dray::CLOUD).build(look))
        .child(buy);
    let card = card(look, [row.build(look)]);
    Section::new("Extra hours")
        .child(card)
        .children(failure(look, error))
        .build(look)
}

/// The page's menus: at the interface's size, hung off their button's right end.
fn float(app: &App, menu: Menu<App>) {
    app.float(|layer| {
        menu.ui_text()
            .align_end()
            .build(app.look(), layer, |app: &mut App, _| app.menu = None);
    });
}

/// The machine the bots share, and each agent's sign-in on it: Claude Code,
/// Codex and GitHub always, any other agent once signed in there, and Add
/// agent for the rest.
fn machine_section(app: &App, machine: &Server, signs: &Signs) -> El {
    let look = app.look();
    let on = |a: &SignInAgent| signs.who(*a).is_some();
    let offered = more_on(Some(machine)).into_iter().filter(|a| !on(a)).collect();
    let rows = SIGN_IN_AGENTS.into_iter().chain(MORE.into_iter().filter(on));
    let named = CardRow::new(machine.name.clone())
        .icon(IconTile::new(&dray::SERVERS).build(look))
        .detail(SPECS)
        .build(look);
    let reading = machine.status == ServerStatus::Connected;
    let mut section = Section::new("Machine");
    if let Some(add) = add_agent(app, offered, "Add agent", Variant::Ghost, false) {
        section = section.action(add);
    }
    section
        .child(card(look, [named]))
        .child(card(look, rows.map(|s| sign_in_row(look, s, signs, reading))))
        .build(look)
}

fn sign_in_row(look: &Look, agent: SignInAgent, signs: &Signs, reading: bool) -> El {
    let c = &look.c;
    let who = signs.all.as_ref().map(|_| signs.who(agent));
    let line: Option<Words> = match who {
        // Asleep with nothing known, nothing is said: no read is coming.
        None => reading.then(|| spinner(12.0, c.muted_foreground).into()),
        Some(who) => Some(who.unwrap_or("Not signed in").into()),
    };
    let label = match who.flatten() {
        Some(_) => "Sign in again",
        None => "Sign in",
    };
    let sign_in = button(&format!("cloud/sign-in/{}", agent.label()), label, Variant::Outline)
        .build(look)
        .on_press(move |app: &mut App| state::sign_in(app, agent));
    let row = CardRow::new(agent.label())
        .icon(IconTile::new(mark(agent, 16.0, c.foreground)).build(look))
        .child(sign_in);
    match line {
        Some(line) => row.detail(line),
        None => row,
    }
    .build(look)
}

/// Add agent (`AddAgentMenu.tsx`): a menu of `agents`, each with its own mark,
/// picked to sign that one in. Nothing where there are none to add.
pub fn add_agent(app: &App, agents: Vec<SignInAgent>, label: &str, variant: Variant, disabled: bool) -> Option<El> {
    if agents.is_empty() {
        return None;
    }
    let look = app.look();
    let ink = icons::Ink::lit(look.var("--popover-foreground"), look.var("--accent-foreground"));
    if let Some(open) = app.menu(ADD_MENU) {
        let item = |agent: SignInAgent| {
            Item::new(agent.label())
                // This menu's rows are `gap-2`, 2px past the kit's.
                .lead(row().pr(2.0).child(mark(agent, 16.0, ink)))
                .on_select(move |app: &mut App, _| state::sign_in(app, agent))
                .into()
        };
        let entries = agents.into_iter().map(item).collect();
        let menu = Menu::new(ADD_MENU, open.at.clone(), entries).width(200.0);
        float(app, menu);
    }
    let add = button("cloud/add-agent-button", label, variant)
        .leading(icon(&lucide::PLUS, 14.0).color(look.c.foreground))
        .disabled(disabled)
        .menu_open(app.menu(ADD_MENU).is_some())
        .build(look);
    Some(menu_trigger(add, |app: &mut App, _| {
        app.open_menu(ADD_MENU, At::Key("cloud/add-agent-button".into(), Side::Bottom))
    }))
}
