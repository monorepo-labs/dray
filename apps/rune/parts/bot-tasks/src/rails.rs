//! The lines that tie a subtask to the task that started it (`LineageRails.tsx`).

use rune::{El, el};
use ui_base::{App, over};

/// From the row's left edge to the middle of a task's face, one level of
/// nesting, and how far the elbow reaches before the title starts.
const RAIL_X: f32 = 18.0;
const STEP: f32 = 20.0;
const ELBOW: f32 = 12.0;

/// Where a subtask's content starts: just past the elbow onto its parent's rail.
pub fn indent(depth: usize) -> f32 {
    RAIL_X + (depth as f32 - 1.0) * STEP + ELBOW
}

/// `guides` holds a flag per level above: whether that line carries on below.
/// `mid` is where the elbow meets the row, `clear` how far under it the row's
/// own rail starts, past a face it would cross.
pub fn rails(app: &App, guides: &[bool], opens: bool, mid: f32, clear: f32) -> Vec<El> {
    let look = app.look();
    // Opaque, so a joint is no brighter than the line.
    let ink = over(look.var("--sidebar-border"), look.sheet());
    // Rows touch, so a line that reaches its row's foot meets the next one's.
    let down = |level: usize, top: f32| {
        let x = RAIL_X + level as f32 * STEP;
        el().pin(Some(x), Some(top), None, Some(0.0)).w(1.0).fill(ink)
    };
    let mut out = Vec::new();
    if let Some((carries_on, above)) = guides.split_last() {
        let open = above.iter().enumerate().filter(|(_, open)| **open);
        out.extend(open.map(|(level, _)| down(level, 0.0)));
        let level = above.len();
        let x = RAIL_X + level as f32 * STEP;
        out.push(if *carries_on {
            down(level, 0.0)
        } else {
            el().absolute(x, 0.0).size(1.0, mid).fill(ink)
        });
        out.push(el().absolute(x + 1.0, mid).size(ELBOW - 5.0, 1.0).fill(ink));
    }
    if opens {
        out.push(down(guides.len(), mid + clear));
    }
    out.into_iter().map(El::a11y_hidden).collect()
}
