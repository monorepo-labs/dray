//! `TaskChip.tsx`: the tasks on an issue or a pull request, on its row.

use rune::{Align, Cursor, El, Side, Tx, icon, row, text};
use ui_icons::hero;

use crate::menu::TEXT as MENU_TEXT;
use crate::{At, Entry, Item, Layer, Look, Menu, TABULAR, css_transition, focus_ring, menu_trigger};

/// A task as the chip names it.
pub struct ChipTask {
    pub session: String,
    pub title: String,
    pub archived: bool,
    /// Its bot's name, and the bot's face at 14px.
    pub bot: Option<(String, El)>,
}

/// A task's mark: its bot's face, or the bubble a session's tab wears.
fn mark(look: &Look, task: &mut ChipTask, ink: rune::Color) -> (Option<String>, El) {
    match task.bot.take() {
        Some((name, face)) => (Some(name), face),
        None => (
            None,
            icon(&hero::CHAT_BUBBLE_OVAL_LEFT, 12.0)
                .color(ink)
                .group_color(look.c.foreground)
                .group_motion(css_transition(), css_transition()),
        ),
    }
}

/// The chip: the newest task's mark, and a count only past one. `latest` is that
/// task and `count` how many there are. Nothing for none.
///
/// The caller chains what a press does: one task opens, several show in the row's
/// own details, or in [`task_chip_menu`] where it has none.
pub fn task_chip(look: &Look, key: &str, latest: Option<ChipTask>, count: usize) -> Option<El> {
    let mut latest = latest?;
    let c = &look.c;
    let (bot, mark) = mark(look, &mut latest, c.muted_foreground);
    let label = match bot {
        _ if count > 1 => format!("{count} tasks"),
        Some(bot) => format!("{bot} is working on this"),
        None => format!("Open task {}", latest.title),
    };
    let chip = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .items_center()
        .gap(4.0)
        .px(if count > 1 { 6.0 } else { 4.0 })
        .py(1.0)
        .radius(100.0)
        .border(1.0, c.border)
        .border_layout()
        .hover_fill(look.var("--sidebar-accent"))
        .hover_motion(css_transition(), css_transition())
        // The row under it opens on a press that reaches it.
        .press_on_return()
        .child(mark)
        .children((count > 1).then(|| {
            text(count.to_string())
                .font(TABULAR)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .group_motion(css_transition(), css_transition())
        }));
    Some(focus_ring(look, chip))
}

/// The chip's menu, for a row with nowhere else to list them.
pub fn task_chip_menu<S: 'static>(
    look: &Look,
    layer: &mut Layer,
    key: &str,
    tasks: Vec<ChipTask>,
    on_open: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    close: impl Fn(&mut S, &mut Tx) + 'static,
) {
    let entries: Vec<Entry<S>> = tasks
        .into_iter()
        .map(|mut task| {
            let (bot, mark) = mark(look, &mut task, look.var("--popover-foreground"));
            let title = match bot {
                Some(bot) => format!("{bot} · {}", task.title),
                None => task.title,
            };
            let (open, session) = (on_open.clone(), task.session);
            let item = Item::new(title)
                .lead(mark)
                .truncate()
                .on_select(move |s, tx| open(s, &session, tx));
            match task.archived {
                true => item.trail(
                    text("Settled")
                        .font(MENU_TEXT)
                        .color(look.c.muted_foreground)
                        .group_color(look.c.foreground),
                ),
                false => item,
            }
            .into()
        })
        .collect();
    Menu::new(format!("{key}/menu"), At::Key(key.to_owned(), Side::Bottom), entries)
        .align(Align::End)
        .width(288.0)
        // The row under it still answers.
        .modal(false)
        .build(look, layer, close);
}

/// Makes a chip the trigger of its menu, for a row with no details to show instead.
pub fn opens_menu<S: 'static>(chip: El, open: bool, press: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    menu_trigger(chip, press).expanded(open)
}
