use rune::{El, LineCap, LoopSpec, Shape, TextStyle, canvas, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, type_};
use ui_turns::todos::{Status, Todo};

use crate::shimmer::{MASKS, laid, light, name};
use crate::{Button, Look, Size, TRANSITION, Variant};

/// [`crate::shimmer`] that wraps, for a todo longer than its line.
fn wrapping_shimmer(look: &Look, id: &str, words: &str, font: TextStyle) -> El {
    let line = |ink| text(words).font(font).wrap().color(ink);
    let key = name(id, words);
    let wide = laid(&key);
    let lit = |wide| light(wide, MASKS, line(look.c.foreground).w_full());
    col()
        .child(line(look.c.muted_foreground).key(key))
        .children(wide.map(lit))
}

/// A todo's box. Drawn here since Lucide's three would come out three sizes.
fn todo_mark(look: &Look, status: Status) -> El {
    let c = &look.c;
    let box_ = match status {
        Status::Completed => c.accent_add,
        _ => fade(c.muted_foreground, 0.25),
    };
    let shape = Shape::new().rounded_rect([0.0, 0.0, 16.0, 16.0], 6.0, box_);
    let shape = match status {
        Status::Pending => shape,
        Status::InProgress => shape.fill_svg("M8 0h2a6 6 0 0 1 6 6v4a6 6 0 0 1-6 6H8Z", fade(c.foreground, 0.7)),
        Status::Completed => shape.stroke_svg("m4.6 8.3 2.2 2.2 4.6-4.8", 1.7, LineCap::Round, c.background),
    };
    canvas(shape.view_box(16.0, 16.0)).size(16.0, 16.0)
}

/// `TodoList.tsx`: an agent's task list as the checklist it is. `live` lets the
/// line being worked on shimmer: a list is kept after its turn, when nothing is.
pub fn todo_list(look: &Look, todos: &[Todo], live: bool) -> El {
    let c = &look.c;
    let font = TextStyle {
        line_height: type_::line(type_::CHAT.size * 1.375),
        ..type_::CHAT
    };
    let line = |(i, todo): (usize, &Todo)| {
        // React means a finished one to be muted, but its later class wins.
        let ink = match todo.status {
            Status::InProgress => c.foreground,
            Status::Completed | Status::Pending => fade(c.foreground, 0.9),
        };
        let words = if live && todo.status == Status::InProgress {
            wrapping_shimmer(look, &i.to_string(), &todo.content, font)
        } else {
            text(&todo.content).font(font).wrap().color(ink)
        };
        row()
            .key(i.to_string())
            .role("listitem")
            .w_full()
            .gap(8.0)
            .items_start()
            .child(el().pt(2.0).child(todo_mark(look, todo.status)))
            .child(words.min_w(0.0).shrink())
    };
    col()
        .role("list")
        .w_full()
        .gap(6.0)
        .children(todos.iter().enumerate().map(line))
}

/// `RefreshButton`: reads again what its pane shows. Its tooltip is the caller's,
/// which knows the shortcut.
pub fn refresh_button(look: &Look, key: &str, loading: bool) -> El {
    let ink = look.c.muted_foreground;
    let glyph = icon(&lucide::REFRESH_CW, 12.0).color(fade(ink, 0.6)).group_color(ink);
    let glyph = if loading {
        glyph.looping(LoopSpec::rotation(1.0))
    } else {
        glyph
    };
    Button::new(key)
        .name("Refresh")
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .trailing(glyph)
        .build(look)
}

/// The 12px chevron after a line that folds: there on hover, and turned down
/// for as long as it is open. Wants a `hover_group_pointer` above it: focus shows none.
pub fn fold_chevron(look: &Look, open: bool) -> El {
    let (turn, rest) = if open {
        (std::f32::consts::FRAC_PI_2, 1.0)
    } else {
        (0.0, 0.0)
    };
    icon(&lucide::CHEVRON_RIGHT, 12.0)
        .color(look.c.muted_foreground)
        .animated_changes()
        .rotate(turn)
        .rotate_motion(TRANSITION)
        .opacity_motion(TRANSITION)
        .group_opacity(rest, 1.0)
}
