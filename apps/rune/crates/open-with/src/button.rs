use std::time::Duration;

use rune::{Cursor, El, HasPopup, Key, KeyEvent, Side, Tx, el, icon, row, text};
use ui_base::icons::{Ink, app_icon, lucide};
use ui_base::kit::{self, At, Entry, Item, Menu};
use ui_base::{App, fade, radius, type_};

use crate::apps::OpenWith;
use crate::launch::{native, open_with};
use crate::{ExternalApp, Opener, apps, refresh};

/// How long a failed launch stays on the button.
const FAILED: Duration = Duration::from_secs(4);
/// A path on another machine, as the store spells one.
const REMOTE: &str = "dray://";

/// Hands `path` to an editor, a terminal or the file manager. The left half
/// opens it in the app picked last; the menu only picks.
///
/// `id` tells one button from another on the same screen. `line` is asked of an
/// editor that knows how, and ignored for a folder.
///
/// `None` for a path on another machine, which no app here can reach. While no
/// app is known it draws nothing and takes no room, but must still be in the
/// tree: appearing is what asks for the list.
pub fn open_in_button(app: &App, id: &str, path: &str, opener: &'static Opener, line: Option<u32>) -> Option<El> {
    if path.starts_with(REMOTE) {
        return None;
    }
    // The opener's key too: one slot swaps between a folder's button and a file's.
    let key = format!("open-in/{id}/{}", opener.key);
    let all = apps(app).unwrap_or_default();
    let drawn = match (opener.pick)(all, app.prefs.str(opener.key)) {
        Some(pick) => split(app, &key, pick, (opener.choices)(all), path, opener, line),
        None => el().absolute(0.0, 0.0),
    };
    let gone = key.clone();
    let drawn = drawn
        .key(key)
        .on_mount(|app: &mut App, _: &mut Tx| refresh(app))
        // Neither outlives the button, or it would come back failed, or with its menu open.
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            app.part_mut::<OpenWith>().failed.remove(&gone);
            speak(app, &gone);
            if app.menu(&format!("{gone}/menu")).is_some() {
                app.menu = None;
            }
        });
    Some(drawn)
}

fn split(
    app: &App,
    key: &str,
    pick: &ExternalApp,
    choices: Vec<&ExternalApp>,
    path: &str,
    opener: &'static Opener,
    line: Option<u32>,
) -> El {
    let look = app.look();
    let c = &look.c;
    let edge = if look.dark { c.input } else { c.border };
    let hover = look.var("--sidebar-accent");
    let failure = app
        .part::<OpenWith>()
        .and_then(|held| held.failed.get(key))
        .map(|(_, why)| why.clone());

    let half = |name: &str, corners: [f32; 4]| {
        let half = row()
            .key(format!("{key}/{name}"))
            .role("button")
            .h(24.0)
            .items_center()
            .corners(corners)
            .hover_fill(hover)
            .hover_group_pointer()
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer);
        kit::focus_ring(look, half)
    };

    let ink = if failure.is_some() {
        c.destructive
    } else {
        c.muted_foreground
    };
    let mark = match &failure {
        Some(_) => icon(&lucide::TRIANGLE_ALERT, 16.0).color(ink).group_color(c.foreground),
        None => app_icon(pick.icon.as_deref(), 16.0, Ink::lit(ink, c.foreground)),
    };
    let label = opener.label.map_or_else(|| "Open".into(), |label| label(pick));
    let hint = opener
        .hint
        .map_or_else(|| format!("Open in {}", pick.name), |hint| hint(pick, path));
    let (to, target, at) = (pick.clone(), path.to_string(), key.to_string());
    let (hovered, focused) = (at.clone(), at.clone());
    let open = half("open", [radius::MD, 0.0, 0.0, radius::MD])
        .pl(4.0)
        .pr(6.0)
        .gap(6.0)
        .child(mark)
        .child(text(label.clone()).font(type_::UI).color(ink).group_color(c.foreground))
        .label(label)
        .on_hover_change(move |app: &mut App, _, _: &mut Tx| speak(app, &hovered))
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            if !on {
                speak(app, &focused);
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let at = at.clone();
            open_with(app, opener, &to, &target, line, tx, move |app, done, _| {
                answered(app, at, done);
            });
        });

    let hushed = app
        .part::<OpenWith>()
        .is_some_and(|held| held.hushed.as_deref() == Some(key));
    let open = if hushed && failure.is_none() {
        open
    } else {
        open.help_side(Side::Bottom)
            .help_open(failure.is_some())
            .help(failure.unwrap_or(hint))
    };

    let trigger = format!("{key}/pick");
    let menu = format!("{key}/menu");
    let shown = app.menu(&menu);
    let opens = {
        let (menu, trigger) = (menu.clone(), trigger.clone());
        move |app: &mut App| {
            app.open_menu(menu.clone(), At::Key(trigger.clone(), Side::Bottom));
            refresh(app);
        }
    };
    let by_key = opens.clone();
    let chevron = half("pick", [0.0, radius::MD, radius::MD, 0.0])
        .pl(5.0)
        .pr(4.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], edge)
        .child(
            icon(&lucide::CHEVRON_DOWN, 12.0)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        )
        .label("Choose which app to open in")
        .has_popup(HasPopup::Menu)
        .expanded(shown.is_some())
        .on_key(move |app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let down = key.key == Key::Down;
            if down {
                by_key(app);
            }
            down
        })
        .on_press(move |app: &mut App, _: &mut Tx| opens(app));

    if let Some(shown) = shown {
        let entries = entries(app, choices, pick, opener);
        let menu = Menu::new(menu, shown.at.clone(), entries)
            .width(176.0)
            .align_end()
            .no_focus_return();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }

    row()
        .items_center()
        .padding(1.0)
        .radius(radius::MD)
        .border(1.0, edge)
        .child(open)
        .child(chevron)
}

fn entries(app: &App, choices: Vec<&ExternalApp>, pick: &ExternalApp, opener: &'static Opener) -> Vec<Entry<App>> {
    let ink = app.look().var("--popover-foreground");
    let rule = fade(app.look().c.border, 0.8);
    let mut entries = Vec::new();
    let mut last = None;
    for choice in choices {
        if last.is_some_and(|kind| kind != choice.kind) {
            entries.push(Entry::El(
                el().mx(8.0).my(4.0).role("separator").child(kit::dotted(rule)),
            ));
        }
        last = Some(choice.kind);
        let path = choice.path.clone();
        let mut item = Item::new(&choice.name)
            .lead(app_icon(choice.icon.as_deref(), 16.0, ink))
            .truncate()
            .pointer()
            .on_select(move |app: &mut App, _| app.prefs.set(opener.key, path.as_str()));
        if choice.path == pick.path {
            item = item.trail(icon(&lucide::CHECK, 14.0).color(ink));
        }
        entries.push(item.into());
    }
    entries
}

/// What a press came to. A failure stays long enough to read and then goes.
pub(crate) fn answered(app: &mut App, at: String, done: Result<(), String>) {
    let held = app.part_mut::<OpenWith>();
    let Err(why) = done else {
        held.failed.remove(&at);
        return;
    };
    log::warn!("could not open: {why}");
    held.fails += 1;
    let nth = held.fails;
    held.failed.insert(at.clone(), (nth, why));
    held.hushed = Some(at.clone());
    native(app, async { tokio::time::sleep(FAILED).await }, move |app, (), _| {
        retire(app, &at, nth)
    });
}

/// Gives the button at `at` its tooltip back.
fn speak(app: &mut App, at: &str) {
    app.part_mut::<OpenWith>().hushed.take_if(|hushed| hushed == at);
}

/// Clears failure number `nth` off the button at `at`, unless a later one took its place.
pub(crate) fn retire(app: &mut App, at: &str, nth: u64) {
    app.part_mut::<OpenWith>()
        .failed
        .retain(|key, (n, _)| key != at || *n != nth);
}
