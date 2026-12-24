//! What this page draws that the shared Settings rows do not: the setup page's
//! heading, `ServerUpdateLine.tsx` and `SandboxIcon.tsx`.

use rune::{Color, El, Icon, el, icon, row, text};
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

static CUBE: Icon = Icon::svg(
    "bases-cube",
    r##"<svg viewBox="0 0 24 24"><path d="M12 2 21 6.5v11L12 22l-9-4.5v-11z" fill="currentColor"></path></svg>"##,
);
static CUBE_LINES: Icon = Icon::svg(
    "bases-cube-lines",
    r##"<svg viewBox="0 0 24 24"><path d="M3.5 7 12 11.3 20.5 7M12 11.3V21.5" fill="none" stroke="currentColor" stroke-width="1.6"></path></svg>"##,
);
static TILE: Icon = Icon::svg(
    "bases-tile",
    r##"<svg viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="5" fill="currentColor"></rect></svg>"##,
);
static PROMPT: Icon = Icon::svg(
    "bases-prompt",
    r##"<svg viewBox="0 0 24 24"><path d="m8 9 3 3-3 3M13 15h3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"></path></svg>"##,
);
static BRACKETS: Icon = Icon::svg(
    "bases-brackets",
    r##"<svg viewBox="0 0 24 24"><path d="M10 8H8.5v8H10M14 8h1.5v8H14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"></path></svg>"##,
);

/// A sandbox provider's mark. A plugin's is its name's first letter.
pub fn provider_icon(look: &Look, provider: &str, name: &str, size: f32, ink: Color) -> El {
    let (under, over) = match provider {
        "boat" => return icon(&ui_base::icons::dray::BOAT, size).color(ink),
        "instabox" => (&CUBE, icon(&CUBE_LINES, size)),
        "agent37" => (&TILE, icon(&PROMPT, size)),
        "e2b" => (&TILE, icon(&BRACKETS, size)),
        _ => {
            let font = rune::TextStyle {
                line_height: size,
                ..rune::TextStyle::new(size * 14.0 / 24.0, 700.0)
            };
            let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            (&TILE, row().size(size, size).center().child(text(letter).font(font)))
        }
    };
    el().size(size, size)
        .child(icon(under, size).color(ink).absolute(0.0, 0.0))
        .child(over.color(look.c.card).absolute(0.0, 0.0))
}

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
