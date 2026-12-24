//! Model, effort, stance, agent, project, worktree and machine pickers.
//!
//! A stand-in. PARTS.md, "pickers", says what goes here.

use ui_base::Part;

pub struct Pickers;

impl Part for Pickers {
    fn id(&self) -> &'static str {
        "pickers"
    }
}
