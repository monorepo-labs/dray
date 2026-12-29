use std::collections::HashMap;
use std::time::Duration;

use rune::{Cursor, Curve, Easing, El, Tx, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::focus_ring;
use ui_base::{App, radius, type_};

/// How long a copy says so (`useCopied`).
const COPIED: Duration = Duration::from_millis(1600);

/// `transition-colors`.
const COLORS: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// The chips that have just copied, each with which copy it was: a second one
/// restarts the wait, and the first one's end must not cut it short.
#[derive(Default)]
struct Copied {
    chips: HashMap<String, u64>,
    count: u64,
}

/// A shell line with a copy on it, for the reader to run in their own terminal.
///
/// Full width, so the line has room to be read whole. Beside a button in a row,
/// chain `.w(0.0).grow(1.0)` to share the row instead of pushing it off.
pub fn command_chip(app: &App, key: &str, command: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let copied = app.part::<Copied>().is_some_and(|c| c.chips.contains_key(key));
    let glyph = if copied { &lucide::CHECK } else { &lucide::COPY };
    let (id, line) = (key.to_string(), command.to_string());
    let button = row()
        .key("copy")
        .role("button")
        .label(format!("Copy {command}"))
        .size(24.0, 24.0)
        .center()
        .radius(radius::SM)
        .cursor(Cursor::Pointer)
        .hover_group_pointer()
        .hover_motion(COLORS, COLORS)
        .hover_fill(look.var("--sidebar-accent"))
        .child(icon(glyph, 14.0).color(c.muted_foreground).group_color(c.foreground))
        .on_press(move |_: &mut App, tx: &mut Tx| {
            let id = id.clone();
            tx.copy_then(line.clone(), move |app: &mut App, copied, _| match copied {
                Ok(()) => mark(app, id),
                // A button has nowhere to put an error, and no check mark is the honest answer.
                Err(e) => log::warn!("failed to copy: {e:?}"),
            });
        });
    row()
        .key(key)
        .w_full()
        .h(32.0)
        .min_w(0.0)
        .pl(12.0)
        .pr(4.0)
        .gap(8.0)
        .items_center()
        .radius(radius::MD)
        .border(1.0, if look.dark { c.input } else { c.border })
        .border_layout()
        .child(
            text(command)
                .font(type_::CODE)
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(focus_ring(look, button))
}

fn mark(app: &mut App, id: String) {
    let held = app.part_mut::<Copied>();
    held.count += 1;
    let copy = held.count;
    held.chips.insert(id.clone(), copy);
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(COPIED);
        handle.update(move |app, _| unmark(app, &id, copy));
    });
}

fn unmark(app: &mut App, id: &str, copy: u64) {
    let held = app.part_mut::<Copied>();
    if held.chips.get(id) == Some(&copy) {
        held.chips.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_outlasts_the_first_ones_wait() {
        let mut app = App::bare();
        mark(&mut app, "a".into());
        mark(&mut app, "a".into());
        mark(&mut app, "b".into());
        let copied = |app: &mut App, id| app.part_mut::<Copied>().chips.contains_key(id);
        unmark(&mut app, "a", 1);
        assert!(copied(&mut app, "a"));
        unmark(&mut app, "a", 2);
        assert!(!copied(&mut app, "a") && copied(&mut app, "b"));
    }
}
