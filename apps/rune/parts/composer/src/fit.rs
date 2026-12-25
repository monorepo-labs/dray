//! Whether the text and the controls share one line. Past one line the text has
//! the card's whole width and the controls drop under it, so the resting height
//! never changes.
//!
//! React measures the drawn text after each commit. Here the draft's own width
//! says it before anything is drawn, so no keystroke is a frame late.

use ui_base::{App, laid_width, type_};

use crate::state::{self, Shown, State, of};

/// The gap beside the text, and the text's own padding on both sides.
const BESIDE: f32 = 12.0;
/// Back beside the controls only once it fits there with this to spare, or a
/// draft at the boundary would trade the two layouts for ever.
const BACK: f32 = 16.0;

/// What the text and the controls are laid out in, by key.
pub const ROW: &str = "composer/line";
pub const CONTROLS: &str = "composer/controls";

pub fn again(app: &mut App) {
    let new = is_new(app);
    let State {
        shown, row, controls, ..
    } = state::state(app);
    if let Some(shown) = shown.as_mut().filter(|_| *row > 0.0) {
        shown.stacked = stacks(shown, new, *row, *controls);
    }
}

fn stacks(shown: &Shown, new: bool, row: f32, controls: f32) -> bool {
    let value = shown.editor.value();
    !value.is_empty() && {
        let room = row - controls;
        let limit = match (shown.stacked, new) {
            (true, _) => room - BACK,
            (false, false) => room - BESIDE,
            // A new task's text has no padding of its own.
            (false, true) => room - 4.0,
        };
        value.contains('\n') || shown.editor.width(type_::PROMPT) > limit
    }
}

/// Where the room for them changed: the window, the panel, the microphone.
pub fn measured(app: &mut App, row: Option<f32>, controls: Option<f32>) {
    let state = state::state(app);
    state.row = row.unwrap_or(state.row);
    state.controls = controls.unwrap_or(state.controls);
    again(app);
}

/// In the room there is now, not what [`measured`] last heard: a panel that opens
/// would wrap the text a frame after the rest.
pub fn stacked(app: &App) -> bool {
    let Some(shown) = of(app).and_then(|s| s.shown.as_ref()) else {
        return false;
    };
    match (laid_width(ROW), laid_width(CONTROLS)) {
        (Some(row), Some(controls)) if row > 0.0 => stacks(shown, is_new(app), row, controls),
        _ => shown.stacked,
    }
}

/// The new task's own layout, which a bot with something to say opens without.
pub fn is_new(app: &App) -> bool {
    app.nav.page == ui_base::Page::NewTask && welcoming(app).is_none()
}

/// The bot whose first chat the new-task page is, where it speaks first.
pub fn welcoming(app: &App) -> Option<&ui_base::dray_core::bots::Bot> {
    let id = app
        .nav
        .new_bot
        .as_deref()
        .filter(|_| app.nav.page == ui_base::Page::NewTask)?;
    let bot = app.store.bots.iter().find(|b| b.id == id)?;
    let welcome = bot.welcome.as_deref().is_some_and(|s| !s.is_empty());
    (welcome || !bot.greeting.is_empty()).then_some(bot)
}
