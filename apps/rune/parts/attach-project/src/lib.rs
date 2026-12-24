//! Attaching or cloning a project, switching branch, removing a worktree.
//!
//! A stand-in. PARTS.md, "attach-project", says what goes here.

use ui_base::Part;

pub struct AttachProject;

impl Part for AttachProject {
    fn id(&self) -> &'static str {
        "attach-project"
    }
}
