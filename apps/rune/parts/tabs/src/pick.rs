//! A bot row's Diff or Files tab: the view on the session it picked, whose list
//! has the picker at its head (`pickBody` and `PickTarget.tsx`).

use rune::{El, Side, Tx, col, row, text};
use ui_base::faces::{Avatar, Face, face_of};
use ui_base::kit::{At, PickOption, pick_target, pick_target_menu};
use ui_base::{App, Place, type_};

use crate::marks::Mark;
use crate::row::{Rows, bot_tasks, item_of, pick_title, row as shown_row, rows, working};
use crate::tasks::{Pick, PickKind, Strip, repick};

/// The side column of Diff and Files alike.
const COLUMN: f32 = 288.0;

/// What a bot's row shows while its view is a pick.
pub fn body(app: &App) -> Option<El> {
    let shown = shown_row(app)?;
    let of = shown.strip.as_ref()?;
    shows(app, of, rows(app).lit_pick(&of.bot)?)
}

/// A pick in a split card, whichever is lit.
pub fn split(app: &App, id: &str) -> Option<El> {
    let shown = shown_row(app)?;
    let of = shown.strip.as_ref()?;
    shows(app, of, rows(app).pick(&of.bot, id)?)
}

fn shows(app: &App, of: &Strip, pick: &Pick) -> Option<El> {
    let item = item_of(app, pick.session(of));
    // A deleted worktree leaves `cwd` on the project root, whose tree is not
    // this task's work.
    if item.is_none_or(|i| i.worktree_removed) {
        return Some(gone(app, &of.bot, pick, item.is_some()));
    }
    app.draw(Place::View(pick.kind.view(), &pick.key(of)))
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

/// The picker over the list of the view `key` names, where that is a pick's.
pub fn head(app: &App, key: &str) -> Option<El> {
    let id = key.strip_prefix("pick:")?.split(':').next()?;
    let shown = shown_row(app)?;
    let bot = shown.bot()?;
    Some(picker(app, bot, rows(app).pick(bot, id)?))
}

/// The bot's own face, a task's, or the orb while it works.
fn face(app: &App, bot: &str, target: &str) -> El {
    if target != bot {
        let mark = if working(app, target) {
            Mark::Working
        } else {
            Mark::Face(target.into())
        };
        return mark.el(app, app.look().c.muted_foreground);
    }
    let bot = app.store.bots.iter().find(|b| b.id == bot);
    let chat = bot
        .and_then(|b| app.store.bot_session(b))
        .map(|i| i.session_id.as_str());
    let mood = face_of(
        chat.is_some_and(|id| working(app, id)),
        chat.is_some_and(|id| app.store.asking(id)),
        false,
    );
    let own = bot.and_then(|b| b.avatar.as_ref()).map(|a| Avatar {
        shape: a.shape.clone(),
        hue: a.hue as f32,
        colour: a.colour.clone(),
    });
    Face::new(target, own.as_ref()).mood(mood).el(app.look())
}

/// Which session the tab shows. The tab itself carries the same title, so this
/// is where it is changed rather than where it is said.
fn picker(app: &App, bot: &str, pick: &Pick) -> El {
    let look = app.look();
    let key = format!("tabs/target/{}", pick.id);
    let open = app.menu(&key).is_some();
    if open {
        let own = (pick.kind == PickKind::Files).then_some(bot);
        let tasks = bot_tasks(app, bot).into_iter().map(|t| t.session_id.as_str());
        let option = |target: &str| PickOption {
            session: target.into(),
            title: pick_title(app, bot, target),
            face: face(app, bot, target),
        };
        let options = own.into_iter().chain(tasks).map(option).collect();
        let (bot, id) = (bot.to_string(), pick.id.clone());
        let on_pick = move |app: &mut App, to: &str, _: &mut Tx| {
            repick(&mut app.part_mut::<Rows>().picks, &bot, &id, to);
        };
        let shut = |app: &mut App, _: &mut Tx| app.menu = None;
        app.float(|layer| pick_target_menu(look, layer, &key, options, &pick.target, on_pick, shut));
    }
    let title = pick_title(app, bot, &pick.target);
    let at = key.clone();
    pick_target(
        look,
        &key,
        face(app, bot, &pick.target),
        &title,
        open,
        move |app: &mut App, _: &mut Tx| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)),
    )
}
