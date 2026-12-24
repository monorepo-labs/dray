//! What only the operating system does: menus, notifications, badge, deep links, quit.
//!
//! A stand-in. PARTS.md, "desktop", says what goes here.

use ui_base::Part;

pub struct Desktop;

impl Part for Desktop {
    fn id(&self) -> &'static str {
        "desktop"
    }
}
