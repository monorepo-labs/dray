//! The inline marks a prompt's bubble draws (`InlineMark.tsx`), shared by the
//! one sent and the one still waiting.

use rune::SpanBox;
use ui_text::highlight::{Kind, Known, Segment, highlight_segments};
use ui_theme::{Theme, fade, type_};

use crate::render::url_id;
use crate::run::{Ink, Run, Underline};

/// Adds `segment` to `run` as the mark it is, its delimiters dropped. False,
/// and nothing added, where it is not one.
///
/// The marks inside it are drawn too. A tag, a path or a URL there stays the text
/// it was typed as.
pub fn inline_mark(run: &mut Run, segment: &Segment, ink: &Ink, look: &Theme) -> bool {
    let inner = segment.inner.as_deref().unwrap_or_default();
    let within = |run: &mut Run, ink: Ink| {
        for segment in highlight_segments(inner, &Known::default()) {
            if !inline_mark(run, &segment, &ink, look) {
                run.push(&segment.text, &ink);
            }
        }
    };
    match segment.kind {
        Kind::Strong => within(run, Ink { weight: 600.0, ..*ink }),
        Kind::Em => within(run, Ink { slant: true, ..*ink }),
        // Fainter rather than muted: the same words withdrawn, not another kind.
        Kind::Strike => {
            let color = fade(ink.color, 0.6);
            within(
                run,
                Ink {
                    struck: true,
                    color,
                    ..*ink
                },
            );
        }
        Kind::Code => {
            let start = run.at();
            let size = type_::CODE.size;
            run.push(
                inner,
                &Ink {
                    mono: true,
                    size,
                    ..*ink
                },
            );
            let chip = SpanBox::new()
                // What strikes it through fades its fill as well.
                .bg(fade(look.c.muted, if ink.struck { 0.36 } else { 0.6 }))
                .pad(4.0)
                .pad_y(2.0, 2.0)
                .radius(4.0);
            run.boxed(start, chip);
        }
        Kind::Link => {
            let href = segment.href.as_deref().unwrap_or_default();
            let start = run.at();
            within(run, Ink { weight: 500.0, ..*ink });
            link_from(run, start, href, ink);
        }
        _ => return false,
    }
    true
}

/// Adds `label` as a link to `href`, underlined in its own colour at 60%.
pub fn inline_link(run: &mut Run, href: &str, label: &str, ink: &Ink) {
    let start = run.at();
    run.push(label, ink);
    link_from(run, start, href, ink);
}

fn link_from(run: &mut Run, start: usize, href: &str, ink: &Ink) {
    let line = Underline::Always(fade(ink.color, 0.6));
    run.link(start, url_id(href), Some(href.to_string()), line);
}

/// Adds `label` as something to press that is no web address: an issue's tag, a
/// session, a bot. The text's `on_link` hears `id`.
pub fn inline_button(run: &mut Run, id: &str, label: &str, ink: &Ink) {
    let start = run.at();
    run.push(label, ink);
    run.link(start, id.to_string(), None, Underline::Never);
}
