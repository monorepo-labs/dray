use rune::{Cursor, El, row, text};
use ui_theme::{radius, type_};

use crate::{Look, SHADOW_2XS, shadows};

/// `SegmentedRadio` in SettingsPage.tsx: a recessed rail with the picked
/// segment raised on it. Unlike [`crate::segmented`] each is as wide as its
/// word, and nothing slides. `pick` wires a segment's press; the arrow keys,
/// Home and End press the one they land on.
pub fn segmented_radio(
    look: &Look,
    key: &str,
    name: &str,
    labels: &[&str],
    at: usize,
    pick: impl Fn(usize, El) -> El,
) -> El {
    let c = &look.c;
    let segment = |(i, label): (usize, &&str)| {
        let on = i == at;
        let word = text(*label).font(type_::UI);
        let cell = row()
            .key(format!("{key}/{i}"))
            .role("radio")
            .label(*label)
            .checked(on)
            .focus_selected(on)
            .px(12.0)
            .py(4.0)
            .radius(radius::SM)
            .cursor(Cursor::Pointer)
            .hover_group();
        let cell = if on {
            shadows(cell, SHADOW_2XS).fill(c.card).child(word.color(c.foreground))
        } else {
            cell.child(word.color(c.muted_foreground).group_color(c.foreground))
        };
        pick(i, cell.focus_ring(2.0, 0.0, c.ring))
    };
    row()
        .key(key)
        .role("radiogroup")
        .label(name)
        .focus_group()
        .gap(2.0)
        .padding(2.0)
        .radius(radius::LG)
        .fill(c.muted)
        .children(labels.iter().enumerate().map(segment))
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, Tx};

    use super::*;

    fn view(at: &usize, cx: &mut Cx<usize>) -> El {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::Default, true, false);
        segmented_radio(&look, "mode", "Mode", &["System", "Light", "Dark"], *at, |i, e| {
            e.on_press(move |at: &mut usize, _: &mut Tx| *at = i)
        })
    }

    #[test]
    fn tab_lands_on_the_picked_one_and_an_arrow_steps_from_it() {
        let mut rt = Runtime::new(1, view, (400.0, 100.0), Env::new(true, 1.0));
        for key in [Key::Tab, Key::Right] {
            rt.frame(1.0 / 60.0);
            let mods = Mods::default();
            rt.key(KeyEvent { key, mods });
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state, 2);
    }
}
