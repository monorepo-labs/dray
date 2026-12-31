//! Who a line in a chat names (`PartyChip.tsx`), or what.

use rune::{Color, Cursor, El, Icon, Tx, icon, row, text};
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
    let e = chip(app, key, row().children(faces), title, Some((wash, ink)))
        .children(mark)
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, tx));
    expanded.into_iter().fold(e, El::expanded)
}

/// What a line is about where it is nobody, such as a routine: its icon and
/// name. `press` is `None` where there is nothing to open.
pub fn icon_chip(
    app: &App,
    key: impl Into<String>,
    glyph: &'static Icon,
    title: &str,
    press: Option<impl Fn(&mut App, &mut Tx) + 'static>,
) -> El {
    let c = &app.look().c;
    let mark = row()
        .size(20.0, 20.0)
        .center()
        .child(icon(glyph, 16.0).color(c.muted_foreground));
    let lit = press.is_some().then_some((c.muted, c.foreground));
    let e = chip(app, key, mark, title.into(), lit);
    match press {
        Some(press) => e.on_press(move |app: &mut App, tx: &mut Tx| press(app, tx)),
        None => e,
    }
}

/// A mark and a name. `lit` is the wash and ink it takes under the pointer,
/// where a press does something.
fn chip(app: &App, key: impl Into<String>, mark: El, title: String, lit: Option<(Color, Color)>) -> El {
    let look = app.look();
    let name = kit::swept(text(title.clone()))
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .truncate()
        .shrink();
    let e = row()
        .key(key.into())
        .shrink()
        .gap(6.0)
        .items_center()
        .py(2.0)
        .pl(4.0)
        .pr(6.0)
        .radius(12.0)
        .child(mark.shrink_by(0.0));
    let Some((wash, ink)) = lit else {
        return e.child(name);
    };
    let name = name
        .cursor(Cursor::Pointer)
        .group_color(ink)
        .group_motion(kit::TRANSITION, kit::TRANSITION);
    let e = e
        .role("button")
        .label(title)
        .hover_group_pointer()
        .hover_fill(wash)
        .hover_motion(kit::TRANSITION, kit::TRANSITION)
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .child(name);
    kit::focus_ring(look, e)
}
