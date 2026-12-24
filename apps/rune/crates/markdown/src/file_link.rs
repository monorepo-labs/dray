//! A path anywhere in the chat as something that opens (`FileLink.tsx`), and
//! the few small shapes a line of text carries.

use rune::{Color, El, Icon, Link, LinkPaint, TextStyle, Tx, el, rich, row};
use ui_theme::Theme;

use crate::render::{Whose, file_id, linked};

/// A path outside a message, in a tool row or a prompt: `label`, underlined
/// while the pointer is on it. It can sit inside a row that is pressed too.
pub fn file_link(whose: &Whose, path: &str, line: Option<u32>, label: &str, font: TextStyle, color: Color) -> El {
    let link = Link::new(0..label.len(), file_id(path, line))
        .help(path)
        .hover(LinkPaint::new().underline(color));
    let text = rich(label, Vec::new())
        .font(font)
        .color(color)
        .link_menu(false)
        .link(link);
    linked(text, whose)
}

/// Opens a file on this machine outside Dray. The reader's own pick of editor,
/// and the line, come with the `open-with` part.
pub fn open_outside(path: &str, tx: &mut Tx) {
    let Ok(url) = url::Url::from_file_path(path) else {
        return;
    };
    if let Err(e) = tx.open_url(url.as_str()) {
        log::warn!("could not open a file: {e:?}");
    }
}

/// Whether `path` is a picture `dray` filed beside its recordings, the one kind
/// a document's own links show in place.
pub fn is_shot(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let session = parts.next().unwrap_or_default();
    let picture = [".png", ".jpg", ".gif", ".webp"]
        .iter()
        .any(|end| name.strip_suffix(end).is_some_and(|stem| !stem.is_empty()));
    picture
        && !session.is_empty()
        && parts.next() == Some("recordings")
        && matches!(parts.next(), Some("browser" | "browser-dev"))
        && parts.next().is_some()
}

static SHUT: Icon = Icon::svg(
    "markdown-fold-shut",
    r##"<svg viewBox="0 0 10 10" fill="currentColor"><path d="M0 0 8.66 5 0 10Z"/></svg>"##,
);
static OPEN: Icon = Icon::svg(
    "markdown-fold-open",
    r##"<svg viewBox="0 0 10 10" fill="currentColor"><path d="M0 .4H10L5 9.06Z"/></svg>"##,
);
static TICK: Icon = Icon::svg(
    "markdown-tick",
    r##"<svg viewBox="0 0 13 13" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M2.7 6.3 5 8.5 10.3 3.2"/></svg>"##,
);

/// A fold's marker, pointing at its words or down at what it holds.
pub fn triangle(side: f32, open: bool, ink: Color) -> El {
    row().child(rune::icon(if open { &OPEN } else { &SHUT }, side).color(ink))
}

/// A task's box, in a browser's own greys for one that can't be pressed.
pub fn checkbox(look: &Theme, done: bool) -> El {
    let grey = |n: u8| Color::srgb_u8(n, n, n);
    let (edge, inside, full, tick) = match look.dark {
        true => (grey(0x62), grey(0x3b), grey(0x75), grey(0x3b)),
        false => (
            grey(0x76).alpha(0.3),
            Color::TRANSPARENT,
            grey(0x76).alpha(0.3),
            grey(0xeb),
        ),
    };
    let e = el().radius(2.5);
    if !done {
        return e.fill(inside).border(1.0, edge);
    }
    e.fill(full).child(rune::icon(&TICK, 13.0).color(tick))
}

#[cfg(test)]
mod tests {
    use super::is_shot;

    #[test]
    fn only_a_picture_filed_by_dray_is_a_shot() {
        assert!(is_shot("/home/ada/.dray/browser/recordings/s-1/after.png"));
        assert!(is_shot("/home/ada/.dray/browser-dev/recordings/s-1/after.webp"));
        for path in [
            "/home/ada/.dray/browser/recordings/after.png",
            "/home/ada/.dray/browser/recordings/s-1/after.mp4",
            "/home/ada/.dray/browser/recordings/s-1/.png",
            "/home/ada/shots/s-1/after.png",
            "after.png",
        ] {
            assert!(!is_shot(path), "{path}");
        }
    }
}
