use std::borrow::Cow;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::panic::Location;

use rune::{Easing, El, LoopSpec, TextStyle, Transition, el, row, text};
use unicode_segmentation::UnicodeSegmentation;

use crate::Look;

/// How much of the words' box the light covers. CSS draws a gradient twice as wide
/// as the box, lit from 35% to 65% of it, and moves it four widths in 2s: this band,
/// crossing two widths a second.
const BAND: f32 = 0.6;
/// Where a mask's light starts, in its own widths: later in the second than text's.
pub(crate) const MASKS: f32 = -0.8 / BAND;

/// `.shimmer-text`: a light passing over muted words, once a second. One line,
/// cut with "…" where there is no room. `id` is what they are about, as a call's key:
/// the same words about another may have less room.
#[track_caller]
pub fn shimmer(look: &Look, id: &str, words: &str, font: TextStyle) -> El {
    let words = one_line(words);
    let words = words.as_ref();
    let line = |words: &str, ink| text(words).font(font).color(ink);
    let key = name(id, words);
    let wide = laid(&key).unwrap_or_else(|| width(words, font));
    let lit = line(&cut(words, font, wide), look.c.foreground);
    row()
        .shrink()
        .child(line(words, look.c.muted_foreground).truncate().key(key))
        .child(light(wide, -1.0, lit))
}

fn width(words: &str, font: TextStyle) -> f32 {
    rune::text::measure(words, &[], font, None).0
}

/// `words` as Rune shows them where they have `wide` points: as many as fit with "…" after,
/// or all. It will not move a text alone that it has to cut itself.
fn cut(words: &str, font: TextStyle, wide: f32) -> Cow<'_, str> {
    let ends: Vec<usize> = words.grapheme_indices(true).skip(1).map(|(at, _)| at).collect();
    if ends.is_empty() || width(words, font) <= wide + 0.25 {
        return words.into();
    }
    let shown = |end: usize| format!("{}…", words[..end].trim_end());
    let fit = ends.partition_point(|&end| width(&shown(end), font) <= wide + 0.25);
    shown(ends[fit.max(1) - 1]).into()
}

/// `.shimmer-mask`: the same light over a dot `size` wide, to stand on it.
pub fn shimmer_dot(look: &Look, size: f32) -> El {
    let lit = el().size(size, size).radius(size / 2.0).fill(look.c.foreground);
    light(size, MASKS, lit)
}

/// `words` as CSS sets them on one line, where a new line is a space.
fn one_line(words: &str) -> Cow<'_, str> {
    if words.contains(['\n', '\r', '\t']) {
        words.split_whitespace().collect::<Vec<_>>().join(" ").into()
    } else {
        words.into()
    }
}

/// How wide `key` is laid out. `None` before that, and while it is hidden.
pub(crate) fn laid(key: &str) -> Option<f32> {
    rune::memo::layout_with(key, |r| r[2]).filter(|wide| *wide > 0.0)
}

/// What to ask Rune for the width of the words about `id` by.
#[track_caller]
pub(crate) fn name(id: &str, words: &str) -> String {
    let of = (id, words, Location::caller());
    format!(
        "shimmer {:x}",
        BuildHasherDefault::<DefaultHasher>::default().hash_one(of)
    )
}

/// The light over words whose box is `wide`: a window crossing it from `from` of its
/// own widths, and `lit` sliding back inside so it stays over the words.
///
/// Rune moves a clip that fades without walking the window, which it does for a mask.
pub(crate) fn light(wide: f32, from: f32, lit: El) -> El {
    let to = from + 2.0 / BAND;
    let still = |e: El| e.transition(Transition::none()).instant_changes();
    let slide = |from: f32, to: f32| LoopSpec::slide(1.0, [from, 0.0], [to, 0.0]).easing(Easing::LINEAR);
    let lit = still(row().absolute(0.0, 0.0).w_frac(1.0 / BAND).h_full())
        .looping(slide(-from * BAND, -to * BAND))
        .child(lit);
    let half = wide * BAND / 2.0;
    let window = still(el().key("light").absolute(wide, 0.0).w(2.0 * half).h_full())
        .clip_fade_x_linear(half, half)
        .looping(slide(from, to))
        .child(lit);
    // Nor under a round clip, as a pane's corners are, unless a square one keeps it off
    // them. This is all the room it goes through.
    el().key("room")
        .absolute(-wide, 0.0)
        .w(3.0 * wide)
        .h_full()
        .clip_rounded(0.0)
        .a11y_hidden()
        .child(window)
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_theme::type_;

    use super::*;

    const WORDS: &str = "Run the whole suite, twice: naïve “quotes”, 日本語 and 👩‍👩‍👧 too";

    fn drawn(wide: f32, view: fn(&f32, &mut Cx<f32>) -> El) -> Vec<[f32; 4]> {
        let mut rt = Runtime::new(wide, view, (600.0, 100.0), Env::new(true, 2.0));
        rt.frame(0.1);
        rt.instances().iter().map(|i| i.rect).collect()
    }

    /// A command of several lines is one line in its row.
    #[test]
    fn new_lines_are_spaces() {
        assert_eq!(one_line("cd app &&\n\t cargo test"), "cd app && cargo test");
        assert_eq!(one_line("as  it is"), "as  it is");
    }

    #[test]
    fn the_same_words_about_two_things_are_measured_apart() {
        let [one, other] = ["one", "other"].map(|id| name(id, WORDS));
        assert_ne!(one, other);
    }

    /// One glyph off and the light would show another letter than the one it is over.
    #[test]
    fn words_are_cut_where_rune_cuts_them() {
        fn page(wide: f32, words: El) -> El {
            row().child(row().w(wide).child(row().shrink().child(words.font(type_::CHAT))))
        }
        fn theirs(wide: &f32, _: &mut Cx<f32>) -> El {
            page(*wide, text(WORDS).truncate())
        }
        fn ours(wide: &f32, _: &mut Cx<f32>) -> El {
            page(*wide, text(cut(WORDS, type_::CHAT, *wide)))
        }
        for wide in 20..480 {
            let wide = wide as f32 + 0.3;
            assert_eq!(drawn(wide, theirs), drawn(wide, ours), "{wide}");
        }
    }
}
