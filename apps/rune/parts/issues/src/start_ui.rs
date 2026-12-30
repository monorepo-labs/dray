//! Starting work from an issue: a row's two buttons, its task chip, and what
//! the pane draws of the same (`IssueStart.tsx`, `TaskChip.tsx`).

use dray_core::bots::Bot;
use dray_core::issues::{Issue, IssueRef};
use dray_core::store::SessionIndexItem;
use rune::{Color, Cursor, El, Key, KeyEvent, Tx, icon, row, text};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{self, Button, ChipTask, Entry, Item, Menu, Size, Variant, menu_trigger, spinner};
use ui_base::{App, OpenMenu, dray_core, faces, fade, radius, type_};

use crate::header::{below, chevron};
use crate::issue_start::repo_name;
use crate::page;
use crate::start::{self, Act, Button as Which, act_of};

/// A bot's face as its owner drew it, or the one its id gives it.
pub fn face(app: &App, bot: &Bot, size: f32) -> El {
    let own = bot.avatar.as_ref().map(|a| faces::Avatar {
        shape: a.shape.clone(),
        hue: a.hue as f32,
        colour: a.colour.clone(),
    });
    faces::Face::new(&bot.id, own.as_ref())
        .size(size)
        .el(app.look())
        .shrink_by(0.0)
}

/// Whether a row's buttons must stay up: one is running or saying how it went,
/// or its menu is open.
pub fn busy(app: &App, issue: &Issue, row_key: &str) -> bool {
    let acting = |which| act_of(app, &issue.identifier, which).is_some();
    acting(Which::Task) || acting(Which::Bot) || app.menu(&format!("{row_key}/bots")).is_some()
}

/// Start task and Send to bot, on a row.
pub fn quick_actions(app: &App, issue: &IssueRef, row_key: &str) -> El {
    let machines = start::machines_for(app, issue);
    let hint = match &machines {
        None => "Open the issue to pick a project".into(),
        Some(m) if start::is_clone(&m.initial) => {
            format!("Clone {} into ~/dray and start a task", repo_name(issue))
        }
        Some(_) => "Start a task on your last settings".into(),
    };
    let act = act_of(app, &issue.identifier, Which::Task);
    let play = icon(&lucide::PLAY, 12.0).color(app.look().c.foreground);
    let button = ActButton {
        key: format!("{row_key}/start"),
        act,
        mark: Some(play),
        label: "Start task".into(),
        hint,
        disabled: machines.is_none(),
        variant: Variant::Ghost,
    };
    let of = issue.clone();
    let button = button.build(app, move |app, tx| start::quick_start(app, of.clone(), tx));
    let of = issue.clone();
    let send = send_to_bot(
        app,
        &format!("{row_key}/bots"),
        act_of(app, &issue.identifier, Which::Bot),
        false,
        move |app: &mut App, bot: &str, _: &mut Tx| start::quick_send(app, of.clone(), bot),
    );
    row()
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .child(button)
        .children(send)
}

/// One action. Its label gives way to the outcome while one is showing.
struct ActButton<'a> {
    key: String,
    act: Option<&'a Act>,
    mark: Option<El>,
    label: String,
    hint: String,
    disabled: bool,
    variant: Variant,
}

impl ActButton<'_> {
    fn build(self, app: &App, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let look = app.look();
        let c = &look.c;
        let ink = match (self.act, self.variant) {
            (Some(Act::Failed(_)), _) => c.destructive,
            (_, Variant::Default) => c.button_primary_foreground,
            _ => c.foreground,
        };
        let (mark, label, hint) = match self.act {
            Some(Act::Busy) => (Some(spinner(12.0, ink)), self.label, self.hint),
            Some(Act::Done(said)) => {
                let check = icon(&lucide::CHECK, 12.0).color(c.accent_add);
                (Some(check), said.clone(), self.hint)
            }
            Some(Act::Failed(why)) => (self.mark.map(|m| m.color(ink)), self.label, why.clone()),
            None => (self.mark, self.label, self.hint),
        };
        let mut button = Button::new(self.key).name(&label).variant(self.variant).size(Size::Xs);
        if let Some(mark) = mark {
            button = button.leading(mark);
        }
        let words = text(label).font(type_::medium(type_::XS)).color(ink).truncate();
        let e = button.trailing(words).build(look).help(hint).shrink_by(0.0);
        // Not `disabled`, which would take the tooltip that says why with it.
        let running = matches!(self.act, Some(Act::Busy));
        let off = self.disabled;
        let e = match off {
            true => e
                .aria_disabled(true)
                .dim(0.5)
                .hover_fill(Color::TRANSPARENT)
                .cursor(Cursor::Default),
            false => e,
        };
        e.on_press(move |app: &mut App, tx: &mut Tx| {
            if !off && !running {
                press(app, tx);
            }
        })
    }
}

/// Send to bot as a split button: the face names the last bot used and sends to
/// it. The chevron lists the others, and a pick there sends at once.
pub fn send_to_bot(
    app: &App,
    menu: &str,
    act: Option<&Act>,
    in_composer: bool,
    send: impl Fn(&mut App, &str, &mut Tx) + 'static,
) -> Option<El> {
    let look = app.look();
    let last = start::last_bot(app)?;
    let several = app.bots_here().len() > 1;
    let variant = match (in_composer, look.dark) {
        (false, _) => Variant::Ghost,
        (true, true) => Variant::Default,
        (true, false) => Variant::Outline,
    };
    let button = ActButton {
        key: format!("{menu}/send"),
        act,
        mark: Some(face(app, last, 14.0)),
        label: format!("Send to {}", last.name),
        hint: format!("Send it to {}, who starts it when free", last.name),
        disabled: false,
        variant,
    };
    let bot = last.id.clone();
    let mut button = button.build(app, move |app, tx| send(app, &bot, tx)).max_w(176.0);
    // `bg-clip-padding` round a clear border: the fill stops a point short of its box.
    let clipped = |e: El| match variant {
        Variant::Default => e.border(1.0, look.c.composer),
        _ => e,
    };
    button = clipped(button);
    let r = radius::MD;
    if several {
        button = button.corners([r, 0.0, 0.0, r]);
    }
    let ink = match variant {
        Variant::Default => look.c.button_primary_foreground,
        _ => look.c.foreground,
    };
    let more = several.then(|| {
        let id = menu.to_string();
        // One border round both halves in light, a hairline between the fills in dark.
        let overlap = if variant == Variant::Outline { -1.0 } else { 0.0 };
        let e = Button::new(menu)
            .name("Send to another bot")
            .leading(chevron(ink, 12.0))
            .variant(variant)
            .size(Size::Xs)
            .menu_open(app.menu(menu).is_some())
            .build(look)
            .pl(5.0)
            .pr(7.0)
            .ml(overlap)
            .shrink_by(0.0)
            .corners([0.0, r, r, 0.0])
            .help("Send to another bot");
        let e = clipped(e);
        // Its arrows are its own, or ↑ here would step the list.
        menu_trigger(e, move |app: &mut App, _: &mut Tx| below(app, &id))
            .chain_on_key(|_: &mut App, key: &KeyEvent, _: &mut Tx| key.key == Key::Up)
    });
    let gap = if variant == Variant::Outline { 0.0 } else { 1.0 };
    Some(
        row()
            .shrink_by(0.0)
            .items_center()
            .gap(gap)
            .child(button)
            .children(more),
    )
}

/// The bots but the last one used, each sending as it is picked.
pub fn bots_menu(app: &App, open: &OpenMenu, send: impl Fn(&mut App, &str, &mut Tx) + Clone + 'static) {
    let last = start::last_bot(app).map(|b| &b.id);
    let others = app.bots_here().into_iter().filter(|b| Some(&b.id) != last);
    let row = |bot: &Bot| {
        let (id, send) = (bot.id.clone(), send.clone());
        let item = Item::new(&bot.name).lead(face(app, bot, 16.0));
        Entry::Item(item.on_select(move |app: &mut App, tx| send(app, &id, tx)))
    };
    let mut entries = vec![Entry::Label("Send to".into())];
    entries.extend(others.map(row));
    let menu = Menu::new(&open.id, open.at.clone(), entries).width(208.0).align_end();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

pub fn row_bots_menu(app: &App, issue: &IssueRef, open: &OpenMenu) {
    let issue = issue.clone();
    bots_menu(app, open, move |app, bot, _| start::quick_send(app, issue.clone(), bot));
}

/// A bot's face for its own task, else the bubble a session's tab wears.
pub fn task_mark(app: &App, bot: Option<&Bot>) -> El {
    match bot {
        Some(bot) => face(app, bot, 14.0),
        None => icon(&hero::CHAT_BUBBLE_OVAL_LEFT, 12.0).color(app.look().c.muted_foreground),
    }
}

/// Tasks linked to a row's issue. One opens on a press; several show in the pane.
pub fn task_chip(app: &App, issue: &IssueRef, row_key: &str) -> Option<El> {
    let tasks = start::tasks(app, issue);
    let many = tasks.len() > 1;
    let latest = tasks.first().map(|task| ChipTask {
        session: task.session_id.clone(),
        title: task.title.clone(),
        archived: task.archived,
        bot: start::bot_of(app, task).map(|bot| (bot.name.clone(), face(app, bot, 14.0))),
    });
    let e = kit::task_chip(app.look(), &format!("{row_key}/tasks"), latest, tasks.len())?;
    let (opening, of) = (start::opening(app, tasks[0]), issue.clone());
    Some(e.on_press(move |app: &mut App, tx: &mut Tx| {
        if many {
            page::pick(app, Some(of.clone()), tx);
        } else {
            app.act(opening.clone(), tx);
        }
    }))
}

/// Every task linked to the issue, newest first, at the head of the pane.
pub fn tasks(app: &App, issue: &IssueRef) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let tasks = start::tasks(app, issue);
    let heading = match tasks.len() {
        0 => return None,
        1 => "Task".into(),
        n => format!("Tasks · {n}"),
    };
    let quiet = |s: &str| text(s).font(type_::UI).color(c.muted_foreground);
    let line = |task: &&SessionIndexItem| {
        let ink = if task.archived {
            c.muted_foreground
        } else {
            c.foreground
        };
        let id = task.session_id.clone();
        let opening = start::opening(app, task);
        let title = text(&task.title).font(type_::UI).color(ink).truncate();
        let mark = row().size(16.0, 16.0).shrink_by(0.0).center();
        row()
            .key(format!("issue/task/{id}"))
            .role("button")
            .label(task.title.clone())
            .w_full()
            .shrink_by(0.0)
            .items_center()
            .gap(8.0)
            .px(4.0)
            .py(4.0)
            .radius(radius::MD)
            .cursor(Cursor::Pointer)
            .hover_fill(look.var("--sidebar-accent"))
            .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
            .child(mark.child(task_mark(app, start::bot_of(app, task))))
            .child(title.grow(1.0).flex_basis(0.0).min_w(0.0))
            .child(quiet(start::status_of(app, task)).shrink_by(0.0))
            .child(icon(&lucide::CHEVRON_RIGHT, 12.0).color(fade(c.muted_foreground, 0.6)))
            .on_press(move |app: &mut App, tx: &mut Tx| app.act(opening.clone(), tx))
    };
    let list = rune::col()
        .key("issue/tasks")
        .max_h(160.0)
        .scroll(rune::ScrollSpec::default())
        .children(tasks.iter().map(line));
    Some(
        rune::col()
            .shrink_by(0.0)
            .child(
                rune::col()
                    .px(12.0)
                    .py(8.0)
                    .child(row().px(4.0).pb(4.0).child(quiet(&heading)))
                    .child(list),
            )
            .child(ui_base::kit::divider(look)),
    )
}
