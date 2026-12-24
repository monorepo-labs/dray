//! Who a line in a chat names (`PartyChip.tsx`).

use rune::{Cursor, El, Tx, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::faces::{Avatar, Face};
use ui_base::icons::machine_mark;
use ui_base::theme::css::oklch;
use ui_base::{App, kit, type_};

/// A task, by its session id, or a bot, with its own face.
#[derive(Clone, Debug)]
pub struct Party {
    pub id: String,
    pub title: String,
    pub avatar: Avatar,
    /// Set for a task on another machine than the one reading.
    pub machine: Option<String>,
}

impl Party {
    /// One known by its id alone, with the face that id gives it.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Party {
        let id = id.into();
        Party {
            avatar: Avatar::seeded(&id),
            title: title.into(),
            machine: None,
            id,
        }
    }

    pub fn bot(bot: &Bot) -> Party {
        Party {
            id: bot.id.clone(),
            title: bot.name.clone(),
            avatar: Avatar::of(bot),
            machine: None,
        }
    }
}

/// How many faces stand for several.
const FACES: usize = 3;

/// Who a line is about: one's face and name, or several faces stacked and a
/// count. `expanded` where a press opens messages rather than a task.
pub fn party_chip(
    app: &App,
    key: impl Into<String>,
    parties: &[Party],
    expanded: Option<bool>,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let look = app.look();
    let single = match parties {
        [one] => Some(one),
        _ => None,
    };
    let (wash, ink) = single.map_or((look.c.muted, look.c.foreground), |p| {
        let hue = p.avatar.hue;
        (oklch(0.7, 0.12, hue, 0.16), oklch(0.78, 0.12, hue, 1.0))
    });
    let title = single.map_or_else(|| format!("{} tasks", parties.len()), |p| p.title.clone());
    let faces = parties.iter().take(FACES).enumerate().map(|(i, p)| {
        let face = Face::new(p.id.clone(), Some(&p.avatar)).size(20.0).still();
        let lap = if i == 0 { 0.0 } else { -8.0 };
        row().ml(lap).shrink_by(0.0).child(face.key(p.id.clone()).el(look))
    });
    let mark = single.and_then(|p| machine_mark(look, p.machine.as_deref().unwrap_or_default()));
    let e = row()
        .key(key.into())
        .role("button")
        .label(title.clone())
        .hover_group_pointer()
        .hover_fill(wash)
        .hover_motion(kit::TRANSITION, kit::TRANSITION)
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .shrink()
        .gap(6.0)
        .items_center()
        .py(2.0)
        .pl(4.0)
        .pr(6.0)
        .radius(12.0)
        .child(row().shrink_by(0.0).children(faces))
        .child(
            kit::swept(text(title))
                .cursor(Cursor::Pointer)
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .group_color(ink)
                .group_motion(kit::TRANSITION, kit::TRANSITION)
                .truncate()
                .shrink(),
        )
        .children(mark)
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, tx));
    let e = expanded.into_iter().fold(e, El::expanded);
    kit::focus_ring(look, e)
}
