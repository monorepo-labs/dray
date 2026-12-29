//! A bot's tasks at a glance, at the right end of its composer's toolbar
//! (`TaskStatus.tsx`).

use rune::{Cursor, El, LoopSpec, Tx, icon, row, text};
use ui_base::faces::{Orb, OrbState};
use ui_base::icons::lucide;
use ui_base::kit::focus_ring;
use ui_base::{Action, App, PanelTab, fade, radius, type_};

use crate::Counts;

/// Nothing where there are no tasks. A zero is left unsaid.
pub fn draw(app: &App, id: &str) -> Option<El> {
    let Counts {
        working,
        ready,
        checks,
        other,
    } = crate::counts(app, id);
    let shown = working + ready + checks;
    if shown + other == 0 {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let font = type_::medium(type_::XS);
    let part = |glyph: El, n: usize, ink| {
        let n = text(n.to_string()).font(font).font_features([(*b"tnum", 1)]).color(ink);
        row().items_center().gap(4.0).child(glyph).child(n)
    };
    let mut bar = row()
        .key("bot-tasks/status")
        .role("button")
        .label(format!("{}. Open Tasks.", spelled(working, ready, checks, other)))
        .items_center()
        .gap(10.0)
        .radius(radius::MD)
        .px(6.0)
        .py(4.0)
        .hover_fill(fade(c.foreground, 0.08))
        .cursor(Cursor::Pointer)
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::Panel(Some(PanelTab::Tasks)), tx));
    if working > 0 {
        let orb = Orb::new(OrbState::Gyro).size(14.0).el(look);
        bar = bar.child(part(orb, working, c.foreground));
    }
    if ready > 0 {
        let glyph = icon(&lucide::GIT_PULL_REQUEST, 13.0).color(c.accent_add);
        bar = bar.child(part(glyph, ready, c.accent_add));
    }
    if checks > 0 {
        // The number stays grey: yellow text is what a task waiting on the reader wears.
        let glyph = icon(&lucide::CIRCLE_DASHED, 13.0)
            .color(c.accent_command)
            .looping(LoopSpec::rotation(3.0));
        bar = bar.child(part(glyph, checks, c.muted_foreground));
    }
    if other > 0 && shown > 0 {
        let more = text(format!("+{other}")).font(font).font_features([(*b"tnum", 1)]);
        bar = bar.child(more.color(c.muted_foreground));
    } else if other > 0 {
        let orb = Orb::new(OrbState::Blink).size(14.0).ink(c.muted_foreground).el(look);
        bar = bar.child(part(orb, other, c.muted_foreground));
    }
    Some(focus_ring(look, bar))
}

fn spelled(working: usize, ready: usize, checks: usize, other: usize) -> String {
    let task = if other == 1 { "task" } else { "tasks" };
    let rest = if working + ready + checks > 0 {
        format!("{other} other {task}")
    } else {
        format!("{other} idle {task}")
    };
    let said = [
        (working, format!("{working} working")),
        (ready, format!("{ready} ready to merge")),
        (checks, format!("{checks} with checks running")),
        (other, rest),
    ];
    let said: Vec<_> = said.into_iter().filter(|(n, _)| *n > 0).map(|(_, s)| s).collect();
    said.join(", ")
}

#[cfg(test)]
mod tests {
    use super::spelled;

    #[test]
    fn spells_out_what_is_there_alone() {
        let all = "2 working, 1 ready to merge, 1 with checks running, 8 other tasks";
        assert_eq!(spelled(2, 1, 1, 8), all);
        assert_eq!(spelled(0, 1, 0, 1), "1 ready to merge, 1 other task");
        assert_eq!(spelled(0, 0, 0, 1), "1 idle task");
        assert_eq!(spelled(0, 0, 0, 3), "3 idle tasks");
    }
}
