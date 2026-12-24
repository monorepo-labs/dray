use rune::{El, LineCap, Shape, TextStyle, canvas, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, type_};
use ui_turns::todos::{Status, Todo};

use crate::{Look, shimmer};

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
        line_height: type_::CHAT.size * 1.375,
        ..type_::CHAT
    };
    let line = |(i, todo): (usize, &Todo)| {
        // React means a finished one to be muted, but its later class wins.
        let ink = match todo.status {
            Status::InProgress => c.foreground,
            Status::Completed | Status::Pending => fade(c.foreground, 0.9),
        };
        let words = if live && todo.status == Status::InProgress {
            shimmer(look, &todo.content, font)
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

/// The 12px chevron after a line that folds: there on hover, and turned down
/// for as long as it is open. Wants a `hover_group` above it.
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
        .group_opacity(rest, 1.0)
}
