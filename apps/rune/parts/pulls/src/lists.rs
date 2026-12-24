//! What a pull request's row is made of: its state's glyph, its counts, the
//! chip of its tasks, and the page's search field.

use rune::{Cursor, El, LoopSpec, TextStyle, icon, row, text, text_input};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::github::{PrChecksState, PrMark, PrMarkState};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::{hero, lucide};
use ui_base::kit::{focus_ring, kbd};
use ui_base::theme::Theme;
use ui_base::{Action, App, Shortcut, faces, keycaps, type_};

use crate::inbox::InboxRow;
use crate::{State, data, page, reads, state};

/// Digits all one width, so columns of them line up.
pub const FIGURES: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

/// A bot's own face, or the one its id makes.
pub fn avatar(bot: &Bot) -> faces::Avatar {
    let seeded = || faces::Avatar::seeded(&bot.id);
    let own = bot.avatar.as_ref();
    own.map_or_else(seeded, |a| faces::Avatar {
        shape: a.shape.clone(),
        hue: a.hue as f32,
        colour: a.colour.clone(),
    })
}

/// `Bot · title` for a bot's task, else its title alone.
pub fn task_name(bot: Option<&Bot>, item: &SessionIndexItem) -> String {
    match bot {
        Some(bot) => format!("{} · {}", bot.name, item.title),
        None => item.title.clone(),
    }
}

/// `PrStateIcon.tsx`. Failing checks recolour an open one's own glyph, and its
/// label says so too, since colour alone would not.
pub fn state_icon(look: &Theme, mark: &PrMark) -> El {
    let c = &look.c;
    let (glyph, ink, label) = match mark.state {
        PrMarkState::Merged => (&lucide::GIT_MERGE, c.accent_merged, "Merged"),
        PrMarkState::Open if mark.is_draft => (&lucide::GIT_PULL_REQUEST_DRAFT, c.muted_foreground, "Draft"),
        PrMarkState::Open => (&lucide::GIT_PULL_REQUEST, c.accent_add, "Open"),
    };
    let failing = mark.checks_state == PrChecksState::Failing && matches!(mark.state, PrMarkState::Open);
    if failing {
        icon(glyph, 14.0)
            .color(c.destructive)
            .label(format!("{label}, checks failing"))
    } else {
        icon(glyph, 14.0).color(ink).label(label)
    }
}

/// Checks still going, turning slowly.
pub fn running_icon(look: &Theme) -> El {
    icon(&lucide::CIRCLE_DASHED, 14.0)
        .color(look.c.accent_command)
        .label("Checks running")
        .icon_stroke_scale(0.75)
        .looping(LoopSpec::rotation(3.0))
}

/// Lines added and removed, the minus a real one so it matches the plus.
pub fn counts(look: &Theme, added: u64, removed: u64) -> El {
    let font = type_::UI.mono();
    let some = |n: u64, sign: char, ink| (n > 0).then(|| text(format!("{sign}{n}")).font(font).color(ink));
    let both = added > 0 && removed > 0;
    row()
        .children(some(added, '+', look.c.accent_add))
        .children(both.then(|| text(" ").font(font)))
        .children(some(removed, '−', look.c.destructive))
}

/// A row's tasks: the newest one's mark, and a count past one. One opens; for
/// several the pane lists them.
pub fn task_chip(app: &App, row_: &InboxRow, tasks: &[&SessionIndexItem]) -> Option<El> {
    let look = app.look();
    let c = &look.c;
    let latest = *tasks.first()?;
    let several = tasks.len() > 1;
    let bot = data::bot_of(app, latest);
    let label = match bot {
        _ if several => format!("{} tasks", tasks.len()),
        Some(bot) => format!("{} is working on this", bot.name),
        None => format!("Open task {}", latest.title),
    };
    let mark = match bot {
        Some(bot) => faces::bot_face(look, &avatar(bot), 14.0, faces::Mood::Idle),
        None => icon(&hero::CHAT_BUBBLE_OVAL_LEFT, 12.0)
            .color(c.muted_foreground)
            .group_color(c.foreground),
    };
    let count = several.then(|| {
        text(tasks.len().to_string())
            .font(FIGURES)
            .color(c.muted_foreground)
            .group_color(c.foreground)
    });
    let chip = row()
        .key(format!("pulls/chip/{}", row_.mark.url))
        .role("button")
        .label(label)
        .min_h(match bot {
            _ if several => 22.0,
            Some(_) => 18.0,
            None => 16.0,
        })
        .gap(4.0)
        .px(if several { 7.0 } else { 5.0 })
        .items_center()
        .radius(11.0)
        .border(1.0, c.border)
        .cursor(Cursor::Pointer)
        .hover_fill(look.var("--sidebar-accent"))
        .hover_group()
        .child(mark)
        .children(count);
    let (id, own) = (latest.session_id.clone(), row_.clone());
    Some(
        focus_ring(look, chip).on_press(move |app: &mut App, tx: &mut rune::Tx| {
            if several {
                page::toggle(app, &own);
            } else {
                app.act(Action::Open(id.clone()), tx);
            }
        }),
    )
}

const FIELD: &str = "pulls-search";

/// `PageSearch.tsx`: no fill and no edge, since it is always in the same place.
pub fn search(app: &App) -> El {
    let look = app.look();
    let c = &look.c;
    let edit = state(app).field.as_ref().expect("made with the page");
    let font = TextStyle {
        line_height: 20.0,
        ..TextStyle::new(14.0, 400.0)
    };
    let field = text_input(edit, font)
        .key(FIELD)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(c.foreground)
        .placeholder("Search pull requests", c.muted_foreground)
        .label("Search pull requests")
        .no_focus_ring()
        .on_edit(|app: &mut App| {
            app.part_mut::<State>()
                .field
                .get_or_insert_with(|| rune::TextEdit::new(""))
        })
        .on_input_change(|app: &mut App, _| typed(app))
        .on_input_key(|app: &mut App, key, _| {
            let clears = key.key == rune::Key::Escape && !state(app).query_text().is_empty();
            if clears {
                app.part_mut::<State>().field = Some(focused_blank());
                typed(app);
            }
            clears
        });
    let caps = if edit.focused {
        let esc = (!edit.text.is_empty()).then(|| "Esc".to_string());
        esc.into_iter().collect()
    } else {
        keycaps(app, Shortcut::IssuesSearch)
    };
    row()
        .h(44.0)
        .shrink_by(0.0)
        .gap(8.0)
        .px(12.0)
        .items_center()
        .child(icon(&lucide::SEARCH, 16.0).color(c.muted_foreground))
        .child(field)
        .child(row().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))))
}

/// Cleared, with the caret left where the next search is typed.
fn focused_blank() -> rune::TextEdit {
    let mut edit = rune::TextEdit::new("");
    edit.focused = true;
    edit
}

/// The list follows the field once typing pauses, or at once when it is cleared.
fn typed(app: &mut App) {
    let state = app.part_mut::<State>();
    state.typed += 1;
    let turn = state.typed;
    let settle = |app: &mut App| {
        let query = state_text(app);
        app.part_mut::<State>().query = query;
    };
    if state_text(app).is_empty() || app.handle().is_none() {
        return settle(app);
    }
    reads::later(app, 300, move |app, _| {
        if app.part_mut::<State>().typed == turn {
            settle(app);
        }
    });
}

fn state_text(app: &App) -> String {
    state(app).query_text().trim().to_string()
}

impl State {
    pub fn query_text(&self) -> &str {
        self.field.as_ref().map_or("", |f| f.text.as_str())
    }
}

/// Puts the caret in the search field with what it holds selected, so typing replaces it.
pub fn select_search(app: &mut App, tx: &mut rune::Tx) {
    let edit = app
        .part_mut::<State>()
        .field
        .get_or_insert_with(|| rune::TextEdit::new(""));
    edit.anchor = 0;
    edit.focus = edit.text.len();
    tx.focus(FIELD, false);
}
