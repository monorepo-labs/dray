//! A path anywhere in the chat as something that opens (`FileLink.tsx`), and
//! the few small shapes a line of text carries.

use rune::{Color, El, Icon, Link, LinkPaint, TextStyle, el, rich, row};
use ui_text::borrowed::MediaKind;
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

/// What `path` shows as where `dray` filed it itself, the one place a
/// document's own links show what they lead to.
pub fn filed(path: &str) -> Option<MediaKind> {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let session = parts.next().unwrap_or_default();
    let kind = match name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?.1 {
        "png" | "jpg" | "gif" | "webp" => MediaKind::Image,
        "mp4" => MediaKind::Video,
        _ => return None,
    };
    let ours = !session.is_empty()
        && parts.next() == Some("recordings")
        && matches!(parts.next(), Some("browser" | "browser-dev"))
        && parts.next().is_some();
    ours.then_some(kind)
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
    use super::{MediaKind, filed};

    #[test]
    fn only_what_dray_filed_shows_in_a_document() {
        let at = |name: &str| filed(&format!("/home/ada/.dray/browser/recordings/s-1/{name}"));
        assert_eq!(at("after.png"), Some(MediaKind::Image));
        assert_eq!(at("after.mp4"), Some(MediaKind::Video));
        assert_eq!(at("after.mov"), None);
        let dev = filed("/home/ada/.dray/browser-dev/recordings/s-1/after.webp");
        assert_eq!(dev, Some(MediaKind::Image));
        for path in [
            "/home/ada/.dray/browser/recordings/after.png",
            "/home/ada/.dray/browser/recordings/s-1/.png",
            "/home/ada/shots/s-1/after.png",
            "after.png",
        ] {
            assert_eq!(filed(path), None, "{path}");
        }
    }
}
