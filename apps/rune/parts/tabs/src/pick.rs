//! A bot row's Diff or Files tab: the view on the session it picked, its side
//! column led by the picker (`pickBody` and `PickTarget.tsx`).

use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::faces::{Avatar, Mood, bot_face};
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Menu};
use ui_base::{App, Place, fade, radius, type_};

use crate::marks::Mark;
use crate::row::{Rows, bot_tasks, item_of, pick_title, row as shown_row, rows, working};
use crate::tab::reached;
use crate::tasks::{Pick, PickKind, repick};

/// The side column of Diff and Files alike.
const COLUMN: f32 = 288.0;

/// What a bot's row shows while its view is a pick.
pub fn body(app: &App) -> Option<El> {
    let shown = shown_row(app)?;
    let bot = shown.bot()?;
    let pick = rows(app).lit_pick(bot)?;
    let session = if pick.target == bot { &shown.id } else { &pick.target };
    let item = item_of(app, session);
    // A deleted worktree leaves `cwd` on the project root, whose tree is not
    // this task's work.
    let Some(item) = item.filter(|i| !i.worktree_removed) else {
        return Some(gone(app, bot, pick, item.is_some()));
    };
    let store = pick.store();
    app.draw(Place::Picked {
        view: pick.kind.view(),
        tab: &pick.id,
        store: &store,
        session: &item.session_id,
    })
}

fn gone(app: &App, bot: &str, pick: &Pick, worktree: bool) -> El {
    let c = &app.look().c;
    let why = if worktree {
        "This task's worktree was deleted."
    } else {
        "This task is gone."
    };
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .w(COLUMN)
                .h_full()
                .border_sides([0.0, 1.0, 0.0, 0.0], c.border)
                .child(picker(app, bot, pick)),
        )
        .child(
            col().grow(1.0).min_w(0.0).h_full().center().px(24.0).child(
                text(format!("{why} Pick another."))
                    .font(type_::UI)
                    .color(c.muted_foreground),
            ),
        )
}

/// The picker for the tab `id`, wherever it is drawn.
pub fn target(app: &App, id: &str) -> Option<El> {
    let shown = shown_row(app)?;
    let bot = shown.bot()?;
    Some(picker(app, bot, rows(app).pick(bot, id)?))
}

/// The bot's own face, a task's, or the orb while it works.
fn face(app: &App, bot: &str, target: &str) -> El {
    if let Some(bot) = app.store.bots.iter().find(|b| b.id == bot && b.id == target) {
        let chat = app.store.bot_session(bot).map(|i| i.session_id.as_str());
        let mood = match chat {
            Some(id) if working(app, id) => Mood::Working,
            Some(id) if app.store.asking(id) => Mood::Alive(0.5),
            _ => Mood::Idle,
        };
        let avatar = bot.avatar.as_ref().map_or_else(
            || Avatar::seeded(&bot.id),
            |a| Avatar {
                shape: a.shape.clone(),
                hue: a.hue as f32,
                colour: a.colour.clone(),
            },
        );
        return bot_face(app.look(), &avatar, 16.0, mood);
    }
    let mark = if working(app, target) {
        Mark::Working
    } else {
        Mark::Face(target.into())
    };
    mark.el(app, app.look().c.muted_foreground)
}

/// Which session the tab shows. The tab itself carries the same title, so this
/// is where it is changed rather than where it is said.
fn picker(app: &App, bot: &str, pick: &Pick) -> El {
    let c = &app.look().c;
    let title = pick_title(app, bot, &pick.target);
    let key = format!("tabs/target/{}", pick.id);
    menu(app, bot, pick, &key);
    let anchor = key.clone();
    let button = reached(app.look(), row())
        .key(key.clone())
        .label(format!("Showing {title}. Pick another"))
        .expanded(app.menu(&key).is_some())
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .radius(radius::MD)
        .px(8.0)
        .py(4.0)
        .hover_fill(fade(c.foreground, 0.05))
        .child(face(app, bot, &pick.target))
        .child(
            text(title)
                .font(type_::UI)
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(c.muted_foreground))
        .on_layout_tx(|app: &mut App, [_, _, w, _]: [f32; 4], tx: &mut Tx| {
            app.part_mut::<Rows>().picker_width = w;
            tx.live_only();
        })
        .on_press(move |app: &mut App| app.open_menu(anchor.clone(), At::Key(anchor.clone(), Side::Bottom)));
    row()
        .h(36.0)
        .w_full()
        .items_center()
        .px(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(button)
}

fn menu(app: &App, bot: &str, pick: &Pick, key: &str) {
    let Some(open) = app.menu(key) else { return };
    let own = (pick.kind == PickKind::Files).then(|| bot.to_string());
    let tasks = bot_tasks(app, bot).into_iter().map(|t| t.session_id.clone());
    let entries = own.into_iter().chain(tasks).map(|target| {
        let (bot, id, to) = (bot.to_string(), pick.id.clone(), target.clone());
        let item = ui_base::kit::Item::new(pick_title(app, &bot, &target))
            .lead(face(app, &bot, &target))
            .checked(target == pick.target)
            .on_select(move |app: &mut App, _: &mut Tx| repick(&mut app.part_mut::<Rows>().picks, &bot, &id, &to));
        Entry::Item(item)
    });
    let menu = Menu::new(format!("{key}/menu"), open.at.clone(), entries.collect())
        .width(rows(app).picker_width.max(224.0))
        .ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}
