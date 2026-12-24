//! What this page draws that the shared Settings rows do not: the setup page's
//! heading and `ServerUpdateLine.tsx`.

use rune::{El, Icon, row, text};
use ui_base::kit::{self, Look, grow};
use ui_base::{fade, type_};

use crate::state::Fail;

/// `strokeWidth={2.4}` on a small chevron.
pub static CHEVRON_DOWN: Icon = Icon::svg(
    "bases-chevron-down",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"></path></svg>"##,
);
pub static CHEVRON_UP: Icon = Icon::svg(
    "bases-chevron-up",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"></path></svg>"##,
);
pub static CHEVRON_LEFT: Icon = Icon::svg(
    "bases-chevron-left",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"></path></svg>"##,
);
pub static SPARK: Icon = Icon::svg(
    "bases-spark",
    r##"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"></path></svg>"##,
);

/// The setup page's heading: a count beside the name, tighter to its card.
pub fn heading(look: &Look, title: &str, count: Option<String>, actions: Vec<El>) -> El {
    let ink = look.c.muted_foreground;
    row()
        .w_full()
        .h(32.0)
        .pl(4.0)
        .gap(6.0)
        .items_center()
        .child(text(title.to_string()).font(type_::medium(type_::UI)).color(ink))
        .children(count.map(|n| text(n).font(type_::UI).color(fade(ink, 0.7))))
        .child(grow())
        .children(actions)
}

/// This Mac's own name for itself.
const HERE: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This machine"
};

/// `FailureLine`: a server too old for the call asks for an update, anything
/// else reads as itself. This Mac updates with the app, so its line has no button.
pub fn failure(look: &Look, fail: &Fail) -> El {
    match fail {
        Fail::TooOld => row().w_full().min_h(32.0).items_center().child(
            text(format!("{HERE} needs an update"))
                .font(type_::UI)
                .color(look.c.foreground)
                .wrap(),
        ),
        Fail::Said(said) => text(said.clone())
            .font(type_::UI)
            .color(look.c.destructive)
            .wrap_anywhere(),
    }
}

/// A step still running, said in a line.
pub fn step_line(look: &Look, label: &str) -> El {
    let ink = look.c.muted_foreground;
    row()
        .h(32.0)
        .gap(8.0)
        .items_center()
        .child(kit::spinner(16.0, ink))
        .child(text(label.to_string()).font(type_::medium(type_::UI)).color(ink))
}
