//! An account's Project bases, and its Default size.

use rune::{Cursor, El, Side, Tx, col, icon, row, text};
use ui_base::cloud::{BoatSize, DAYS, auto_label, auto_to_local, clock_time, github_slug};
use ui_base::dray_core::byo_boat::{AutoRebuild, BaseJob, BaseStatus, BoatBase, Every};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{self, At, Button, Entry, Item, Look, Menu, Size, Variant, menu_trigger};
use ui_base::{App, radius, type_};
use ui_settings_rows::{CardRow, IconTile, Section, card};
use ui_signin::Failure;
use ui_signin::failure::failure_line;

use crate::model::{self, AUTO_START, has_base, same_repo};
use crate::rows::CHEVRON_DOWN;
use crate::state::{self, Account, Bases};
use crate::{dialogs, page};

const UPDATE_AGENTS: &str = "Update agents";

pub fn draw(app: &App, id: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let empty = Account::default();
    let held = app.part::<Bases>();
    let account = held.and_then(|h| h.accounts.get(id)).unwrap_or(&empty);
    let missing = model::bases_need(account.signed.as_ref());

    let note = |s: &str| text(s.to_string()).font(type_::XS).color(c.muted_foreground).wrap();
    let mut notes = col().w_full().mt(-4.0).px(4.0).pb(8.0).gap(4.0).child(note(
        "A sandbox with your project built and env set. Each task forks from it, so it starts fast and its builds and tests work.",
    ));
    if let Some(missing) = missing {
        notes = notes.child(
            row()
                .gap(4.0)
                .items_center()
                .child(icon(&lucide::LOCK, 12.0).color(c.muted_foreground))
                .child(note(missing)),
        );
    }

    let projects = &app.store.projects;
    let repos = model::repos(projects.iter().map(|p| p.remote.as_deref()), &account.bases);
    let unset = |repo: &&String| account.base(repo).is_none_or(|b| b.status == BaseStatus::Setup);
    let first = repos.iter().find(unset);
    let mut list: Vec<El> = repos
        .iter()
        .map(|repo| {
            let primary = missing.is_none() && first == Some(repo);
            base_row(app, id, account, repo, missing.is_some(), primary)
        })
        .collect();
    list.push(add_row(look, id, missing.is_some()));

    let behind = account.bases.iter().filter(|b| account.offers_update(b)).count();
    let all = (behind >= 2).then(|| {
        let of = id.to_string();
        update_chip(look, format!("bases/{id}/all"), "Update all")
            .on_press(move |app: &mut App| state::update_all(app, &of))
    });
    let failed = account.error.clone().or_else(|| {
        let error = account.home.as_ref()?.error.clone()?;
        (!error.is_empty()).then_some(Failure::Said(error))
    });

    let failed = failure_line(app, &format!("bases/{id}/failed"), failed.as_ref(), |_, _| {});
    let of = id.to_string();
    let follow = row()
        .key(format!("bases/{id}/on/{}", state::shape(app, id)))
        .absolute(0.0, 0.0)
        .on_mount(move |app: &mut App, _: &mut Tx| state::moved(app, &of));

    if let Some(picking) = &account.picking {
        dialogs::pick_repo(app, id, picking, &account.bases);
    }
    let watched = held
        .and_then(|h| h.watching.as_ref())
        .filter(|(of, _)| of == id)
        .and_then(|(_, repo)| account.base(repo))
        .filter(|b| state::shows_build(b));
    if let Some(base) = watched {
        dialogs::build(app, id, base, &project_name(app, &base.repo), account.log.as_ref());
    }

    let mut heading = Section::new("Project bases");
    if let Some(all) = all {
        heading = heading.action(all);
    }
    let (shown, gone) = (id.to_string(), id.to_string());
    col()
        .key(format!("bases/{id}"))
        .w_full()
        .gap(16.0)
        .on_mount(move |app: &mut App, _: &mut Tx| state::mounted(app, &shown))
        .on_unmount(move |app: &mut App, _: &mut Tx| state::unmounted(app, &gone))
        .child(follow)
        .child(heading.child(notes).child(card(look, list)).build(look))
        .children(failed.map(|f| col().w_full().px(4.0).child(f)))
}

/// The Base from GitHub row's key, for a script to press.
pub fn repo_dialog_key(id: &str) -> String {
    format!("bases/{id}/add")
}

fn add_row(look: &Look, id: &str, locked: bool) -> El {
    let of = id.to_string();
    let inner = CardRow::new("Add from GitHub")
        .icon(IconTile::new(&dray::GIT_HUB).dim(locked).build(look))
        .dim(locked)
        .build(look);
    let e = kit::focus_ring(look, inner)
        .key(repo_dialog_key(id))
        .role("button")
        .label("Add from GitHub")
        .radius(radius::XL);
    if locked {
        return e.disabled(true);
    }
    e.cursor(Cursor::Pointer)
        .hover_fill(look.c.veil_raised)
        .on_press(move |app: &mut App| state::pick_repo(app, &of))
}

/// A base's name: its checkout's, where the reader has one, as Projects shows it.
fn project_name(app: &App, repo: &str) -> String {
    let here = app
        .store
        .projects
        .iter()
        .find(|p| github_slug(p.remote.as_deref()).is_some_and(|slug| same_repo(slug, repo)));
    here.map_or_else(|| model::repo_name(repo).into(), |p| p.name.clone())
}

/// Update Dray, as Settings › Servers' row offers a newer release.
fn update_chip(look: &Look, key: String, label: &str) -> El {
    let name = if label.starts_with("Update") {
        label.to_string()
    } else {
        format!("Update Dray to {label}")
    };
    Button::new(key)
        .label(label)
        .name(name)
        .icon(&lucide::ARROW_UP_FROM_LINE)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .accent(look.c.accent_mention)
        .build(look)
        .pl(9.0)
}

fn short_date(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at).map_or_else(
        |_| "Invalid Date".into(),
        |t| t.with_timezone(&chrono::Local).format("%b %-d").to_string(),
    )
}

fn base_row(app: &App, id: &str, account: &Account, repo: &str, locked: bool, primary: bool) -> El {
    let look = app.look();
    let base = account.base(repo);
    let name = project_name(app, repo);
    let key = |what: &str| format!("bases/{id}/{repo}/{what}");
    let ready = base.is_some_and(has_base);
    let building = base.is_some_and(|b| b.status == BaseStatus::Building);
    // Kept through a job on a built base: a save drops the old snapshot before
    // the new one lands, so `ready` blinks off mid-save.
    let built = ready || (building && base.is_some_and(|b| b.built_at.is_some()));
    let auto = base.and_then(|b| b.auto).map(auto_to_local);
    let to = |act: fn(&mut App, &str, &str)| {
        let (id, repo) = (id.to_string(), repo.to_string());
        move |app: &mut App| act(app, &id, &repo)
    };

    let mut controls = Vec::new();
    if building {
        let spinner = kit::spinner(16.0, look.c.foreground);
        let b = Button::new(key("building"))
            .name("Show build")
            .trailing(spinner)
            .variant(Variant::Outline)
            .size(Size::Sm);
        controls.push(b.build(look).on_press(to(state::watch)));
    } else if ready {
        if let Some(base) = base.filter(|b| account.offers_update(b)) {
            let label = account.latest.as_deref().filter(|_| account.dray_behind(base));
            let chip = update_chip(look, key("update"), label.unwrap_or(UPDATE_AGENTS));
            controls.push(chip.on_press(to(state::update_base)));
        }
        let b = Button::new(key("rebuild"))
            .label("Rebuild")
            .variant(Variant::Outline)
            .size(Size::Sm);
        controls.push(b.build(look).on_press(to(state::rebuild)));
    } else {
        let variant = if primary { Variant::Default } else { Variant::Outline };
        let b = Button::new(key("setup"))
            .label("Set up")
            .variant(variant)
            .size(Size::Sm)
            .disabled(locked);
        controls.push(b.build(look).on_press(to(page::open)));
    }
    if built {
        let (more, menu) = (key("more"), key("menu"));
        let (open, anchor) = (menu.clone(), more.clone());
        let b = Button::new(more)
            .name(format!("{name} base"))
            .icon(&lucide::MORE_HORIZONTAL)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .menu_open(app.menu(&menu).is_some());
        controls.push(menu_trigger(b.build(look), move |app: &mut App, _| {
            app.open_menu(open.clone(), At::Key(anchor.clone(), Side::Bottom));
        }));
        base_menu(app, account, id, repo, &menu, building, auto);
    }

    let detail = base.and_then(|b| detail(app, id, account, b, auto));
    let line = CardRow::new(name)
        .icon(IconTile::new(&dray::FOLDER).build(look))
        .children(controls);
    match detail {
        Some(detail) => line.detail(detail).build(look),
        None => line.build(look),
    }
}

fn detail(app: &App, id: &str, account: &Account, base: &BoatBase, auto: Option<AutoRebuild>) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let word = |s: &str| {
        text(s.to_string())
            .font(type_::XS)
            .color(c.muted_foreground)
            .wrap()
            .shrink()
    };
    let building = base.status == BaseStatus::Building;
    // A cancel puts the base back as it was, so the row says it happened.
    let cancelled = !building && base.status != BaseStatus::Failed && base.cancelled_at.is_some();
    if building {
        let updating = matches!(
            base.job,
            Some(BaseJob::UpdateDray | BaseJob::SignIns | BaseJob::UpdateAgents)
        );
        return Some(word(if updating { "Updating" } else { "Building" }));
    }
    if account.current.as_ref().is_some_and(|r| same_repo(r, &base.repo)) {
        return Some(word("Up to date"));
    }
    if base.status == BaseStatus::Failed {
        let (of, repo) = (id.to_string(), base.repo.clone());
        let link = row()
            .key(format!("bases/{id}/{repo}/failed"))
            .role("button")
            .label("Failed")
            .cursor(Cursor::Pointer)
            .child(text("Failed").font(type_::XS).color(c.destructive))
            .on_press(move |app: &mut App| state::watch(app, &of, &repo));
        return Some(row().child(kit::focus_ring(look, link)));
    }
    let Some(at) = base.built_at.as_deref().filter(|_| has_base(base)) else {
        return cancelled.then(|| word("Build cancelled"));
    };
    let mut line = row()
        .gap(4.0)
        .items_center()
        .child(word(&format!("Ready · {}", short_date(at))));
    if cancelled {
        line = line.child(word("·")).child(word("Build cancelled"));
    }
    match base.failed_apps.len() {
        0 => {}
        n => {
            let said = if n == 1 {
                "1 app failed".into()
            } else {
                format!("{n} apps failed")
            };
            line = line
                .child(word("·"))
                .child(text(said).font(type_::XS).color(c.destructive).wrap().shrink());
        }
    }
    if let Some(auto) = auto {
        let mark = icon(&lucide::REPEAT, 12.0)
            .color(c.muted_foreground)
            .shrink_by(0.0)
            .label("Auto rebuild");
        line = line.child(word("·")).child(mark).child(word(&auto_label(auto)));
    }
    Some(line)
}

fn base_menu(
    app: &App,
    account: &Account,
    id: &str,
    repo: &str,
    menu: &str,
    building: bool,
    auto: Option<AutoRebuild>,
) {
    let Some(open) = app.menu(menu) else { return };
    let to = |act: fn(&mut App, &str, &str)| {
        let (id, repo) = (id.to_string(), repo.to_string());
        move |app: &mut App, _: &mut Tx| act(app, &id, &repo)
    };
    let mut entries: Vec<Entry<App>> = vec![Item::new("Edit").on_select(to(page::open)).into()];
    if account.agent_upkeep() {
        entries.push(
            Item::new(UPDATE_AGENTS)
                .disabled(building)
                .on_select(to(state::update_agents))
                .into(),
        );
    }
    if account.upkeep() {
        entries.push(Entry::Separator);
        entries.push(auto_menu(app.look(), id, repo, auto).into());
    }
    let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
        .align_end()
        .width(184.0)
        .ui_text()
        .submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// Auto rebuild: Off, Daily or Weekly, then the day and time, all in the reader's own zone.
fn auto_menu(look: &Look, id: &str, repo: &str, auto: Option<AutoRebuild>) -> Item<App> {
    // The pick sits beside the chevron, not pushed apart from it.
    let value = |v: &str| {
        let (ink, lit) = (look.c.muted_foreground, look.var("--accent-foreground"));
        row()
            .pl(12.0)
            .gap(6.0)
            .items_center()
            .child(text(v.to_string()).font(type_::UI).color(ink).group_color(lit))
            .child(icon(&lucide::CHEVRON_RIGHT, 16.0).color(ink).group_color(lit))
    };
    let set = |next: Option<AutoRebuild>| {
        let (id, repo) = (id.to_string(), repo.to_string());
        move |app: &mut App, _: &mut Tx| state::set_auto(app, &id, &repo, next)
    };
    let every = auto.map(|a| a.every);
    let from = auto.unwrap_or(AUTO_START);
    let often = |label: &str, pick: Option<Every>| -> Entry<App> {
        Item::new(label)
            .checked(every == pick)
            .keep_open()
            .on_select(set(pick.map(|every| AutoRebuild { every, ..from })))
            .into()
    };
    let mut entries = vec![
        often("Off", None),
        often("Daily", Some(Every::Daily)),
        often("Weekly", Some(Every::Weekly)),
    ];
    if let Some(auto) = auto {
        entries.push(Entry::Separator);
        if auto.every == Every::Weekly {
            let day = |(i, name): (usize, &&str)| -> Entry<App> {
                let next = AutoRebuild { day: i as u8, ..auto };
                Item::new(*name)
                    .checked(i == usize::from(auto.day))
                    .on_select(set(Some(next)))
                    .into()
            };
            entries.push(
                Item::new("Day")
                    .mark(value(DAYS[usize::from(auto.day).min(6)]))
                    .submenu(DAYS.iter().enumerate().map(day).collect())
                    .into(),
            );
        }
        let hour = |h: u16| -> Entry<App> {
            let minute = h * 60;
            Item::new(clock_time(minute))
                .checked(minute == auto.minute)
                .on_select(set(Some(AutoRebuild { minute, ..auto })))
                .into()
        };
        entries.push(
            Item::new("At")
                .mark(value(&clock_time(auto.minute)))
                .submenu((0..24).map(hour).collect())
                .submenu_max_height(320.0)
                .into(),
        );
    }
    let now = match every {
        None => "Off",
        Some(Every::Daily) => "Daily",
        Some(Every::Weekly) => "Weekly",
    };
    Item::new("Auto rebuild")
        .mark(value(now))
        .submenu(entries)
        .submenu_width(168.0)
}

/// `MachineSizeRow`, as the account's Default size.
pub fn size_row(app: &App, id: &str) -> Option<El> {
    let look = app.look();
    let sizes = app.part::<Bases>()?.accounts.get(id)?.sizes.as_ref()?;
    if sizes.sizes.is_empty() {
        return None;
    }
    let menu = format!("bases/{id}/size/menu");
    let key = format!("bases/{id}/size");
    let name = sizes.sizes.iter().find(|s| s.id == sizes.picked).map(|s| &s.name);
    let open = app.menu(&menu);
    let mut b = Button::new(key.clone())
        .variant(Variant::Outline)
        .size(Size::Sm)
        .trailing(icon(&CHEVRON_DOWN, 14.0).color(look.c.foreground))
        .menu_open(open.is_some());
    if let Some(name) = name {
        b = b.label(name.clone());
    }
    if let Some(open) = open {
        let entry = |s: &BoatSize| -> Entry<App> {
            let (of, size) = (id.to_string(), s.id.clone());
            let ink = if s.id == sizes.picked {
                look.var("--popover-foreground")
            } else {
                rune::Color::TRANSPARENT
            };
            Item::new(s.name.clone())
                .trail(icon(&dray::CHECK, 14.0).color(ink))
                .on_select(move |app: &mut App, _: &mut Tx| state::set_size(app, &of, &size))
                .into()
        };
        let menu = Menu::new(
            open.id.clone(),
            open.at.clone(),
            sizes.sizes.iter().map(entry).collect(),
        )
        .align_end()
        .width(208.0)
        .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let button = menu_trigger(b.build(look), move |app: &mut App, _| {
        app.open_menu(menu.clone(), At::Key(key.clone(), Side::Bottom));
    });
    let line = CardRow::new("Default size")
        .icon(IconTile::new(&dray::SERVERS).build(look))
        .child(button);
    Some(line.build(look))
}
