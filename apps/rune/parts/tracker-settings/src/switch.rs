//! `TrackerSwitch.tsx`: the Issues page's name is the tracker on it, and the way
//! to another. It lists only what is on Issues, so it reads the same with one
//! tracker or ten.

use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Entry, Item, Menu, Variant};
use ui_base::{Action, App, fade, type_};

use crate::data::{self, OnIssues, Trackers, account_line, on_page, read_pick};
use crate::mark::mark;

const KEY: &str = "tracker-switch";

/// `None` while no tracker is on the page, whose place is the first screen's.
pub fn draw(app: &App) -> Option<El> {
    let look = app.look();
    let trackers = app.part::<Trackers>()?;
    let rows = trackers.on_issues();
    let value = &on_page(&read_pick(&app.prefs, trackers.view.as_ref()), &rows)?.id;
    let open = app.menu(KEY);
    if let Some(open) = open {
        let mut entries: Vec<Entry<App>> = rows.iter().map(|r| entry(app, trackers, r, r.id == *value)).collect();
        entries.push(add(app).into());
        let menu = Menu::new(KEY, open.at.clone(), entries).width(288.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let name = trackers.name(value);
    let ink = look.c.foreground;
    let button = Button::new(KEY)
        .name(format!("Tracker: {name}"))
        .label(name)
        .leading(mark(app, value, None, |e| e.color(ink)))
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(fade(ink, 0.6)))
        .variant(Variant::Ghost)
        .menu_open(open.is_some())
        .build(look)
        .px(8.0)
        .ml(-4.0);
    Some(button.on_press(|app: &mut App| app.open_menu(KEY, At::Key(KEY.into(), Side::Bottom))))
}

fn entry(app: &App, trackers: &Trackers, tracker: &OnIssues, on: bool) -> Entry<App> {
    let look = app.look();
    let (ink, lit) = (look.var("--popover-foreground"), look.var("--accent-foreground"));
    let id = tracker.id.clone();
    let name = trackers.name(&id);
    let small = |words: String, ink| text(words).font(type_::XS).color(ink).group_color(lit);
    let signed_out = (tracker.account.is_none() && !tracker.reading) || trackers.refused.contains(&id);
    let line = if signed_out {
        Some(small("Signed out. Connect it again".into(), look.c.destructive))
    } else {
        let account = tracker.account.as_ref();
        account.map(|a| small(account_line(a), look.c.muted_foreground).truncate())
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(name.clone())
                .font(type_::UI)
                .color(ink)
                .group_color(lit)
                .truncate(),
        )
        .children(line);
    let check = || row().pin(None, Some(0.0), Some(8.0), Some(0.0)).items_center();
    let drawn = row()
        .hover_group()
        .w_full()
        .pl(6.0)
        .pr(32.0)
        .py(6.0)
        .gap(10.0)
        .items_center()
        .child(mark(app, &id, None, |e| e.color(ink).group_color(lit)))
        .child(words)
        .children(on.then(|| check().child(icon(&lucide::CHECK, 16.0).color(ink).group_color(lit))));
    Item::new(name)
        .checked(on)
        .drawn(drawn)
        .on_select(move |app: &mut App, tx: &mut Tx| data::pick(app, &id, tx))
        .into()
}

fn add(app: &App) -> Item<App> {
    let ink = app.look().var("--popover-foreground");
    let drawn = row()
        .w_full()
        .px(6.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .child(icon(&lucide::PLUS, 16.0).color(ink))
        .child(text("Add a tracker").font(type_::UI).color(ink));
    Item::new("Add a tracker")
        .drawn(drawn)
        .on_select(|app: &mut App, tx: &mut Tx| app.act(Action::OpenSettings("integrations"), tx))
}
