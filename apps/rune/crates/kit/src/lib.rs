//! The React app's `components/ui`, drawn with Rune.
//!
//! Behaviour — focus, keys, dismissal, roles — comes from Rune's own unstyled
//! primitives (`rune_kit_core::headless`); every size and colour here is
//! `components/ui`'s. A widget takes the [`Look`] and answers an [`El`]; the
//! caller chains its own `.on_press(…)`. Anything floating is pushed onto the
//! window's layer, so it is never clipped by what it hangs off.

mod alert;
mod beam;
mod brand;
mod bullets;
mod button;
mod chip;
mod confetti;
mod copied;
mod dialog;
mod escape;
mod field;
pub mod frame;
mod keys;
mod list;
mod menu;
mod pick;
mod picker;
mod question_glyph;
mod radio;
mod rail;
mod reorder;
mod search;
mod shimmer;
mod swipe;
mod tabs;
mod tick;
mod tooltip;
mod typing;
mod wave;
mod work;

pub use alert::{Alert, alert};
pub use beam::{PageVoice, Voice, agent_beam, page_beam, page_beam_shaders, voice_beam};
pub use brand::{brand_cards, brand_heading, brand_indent, brand_tiles};
pub use bullets::continue_list;
pub use button::{Button, Size, Variant};
pub use chip::{ChipTask, opens_menu, task_chip, task_chip_menu};
pub use confetti::{Paper, burst_confetti, confetti_layer};
pub use copied::Copied;
pub use dialog::{Dialog, in_dialog};
pub use escape::cancels_window;
pub use field::{FieldState, Input, busy_field, input, input_box, spinner, switch, switch_disabled};
pub use frame::{CONTROLS_TRAIL, tall_sheet};
pub use keys::{Caps, digit_caps, fold, kbd, shortcut_keys, shortcut_keys_lit};
pub use list::{
    Folds, ListGroup, divider, empty, fold_heading, group_header, group_header_marked, list_row, section_heading,
};
pub use menu::{At, Entry, Item, Menu, menu_trigger, menus_close_on_blur};
pub use pick::{PickOption, Repo, RepoMenu, pick_target, pick_target_menu};
pub use picker::{Picker, PickerGroup, PickerRow, dotted, step};
pub use question_glyph::question_glyph;
pub use radio::segmented_radio;
pub use rail::{rail_pop, rail_trigger};
pub use reorder::{Axis, Drags, Move, Reorder};
pub use search::{Debounced, SEARCH_DEBOUNCE, debounce, page_search, select_page_search};
pub use shimmer::{shimmer, shimmer_dot};
pub use swipe::{HAS_SWIPE, Swipe};
pub use tabs::{Segment, icon_toggle, pill_segmented, segmented, tab_button};
pub use tick::swipe_tick;
pub use tooltip::{Tip, Tips, truncated};
pub use typing::{RENEW, Typing};
pub use wave::{Landed, WAVE_END, bent, landed, page_wave, wave_shaders};
pub use work::{fold_chevron, refresh_button, todo_list};

use list::TABULAR;
use rune::{Anim, Color, Cursor, Curve, Easing, El, HelpLook, Side, Spring, SpringPair, Transition, el};
pub use rune_kit_core::headless;
use ui_theme::{Theme, fade, over, radius, type_};

/// Floating things over the page, in the order they stack.
pub type Layer = Vec<El>;

/// The theme every widget is drawn from.
pub type Look = Theme;

/// Tailwind's `backdrop-blur-xl` is 24px of CSS blur, whose radius is one sigma.
const POPOVER_BLUR: f32 = 24.0;

/// A popover's surface: the fill, and the blur its veil needs to be read over.
pub fn popover_surface(look: &Look, surface: El) -> El {
    veiled(surface, look.c.popover)
}

/// A surface filled `fill`, which on glass lets some of what it lies on through,
/// blurred.
pub fn veiled(surface: El, fill: Color) -> El {
    let surface = surface.fill(fill);
    // Flat palettes fill it solid, where a blur would cost a pass and show nothing.
    if fill.a < 1.0 {
        surface.backdrop_blur(POPOVER_BLUR)
    } else {
        surface
    }
}

/// Tailwind's `transition-*`: 150ms on its own curve.
pub const TRANSITION: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// The same 150ms, for what comes and goes: Rune enters and leaves on springs alone.
pub const ANIMATE: SpringPair = SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.15, 0.0));

/// [`TRANSITION`], where a `const fn` reads better.
pub(crate) const fn css_transition() -> Curve {
    TRANSITION
}

/// The words of a line that is pressed. A selection dragged past takes them, as a
/// page's takes a button's, and the pointer stays an arrow over them. The line
/// wants [`STRAY`] for its `click_slop`.
pub fn swept(words: El) -> El {
    words.selectable(true).cursor(Cursor::Default).copy_breaks(2, 1)
}

/// How far a press on [`swept`] words may stray before it selects them instead.
pub const STRAY: f32 = 8.0;

/// The 3px ring a focused control wears, at half the ring colour.
pub fn focus_ring(look: &Look, e: El) -> El {
    e.focus_ring(3.0, 0.0, fade(look.c.ring, 0.5))
}

/// What a control with no focus style of its own wears: the browser's outline,
/// 2px astride its edge, in half the ring colour.
pub fn outline(look: &Look, e: El) -> El {
    e.focus_ring(2.0, -1.0, fade(look.c.ring, 0.5))
}

/// Tooltips as `tooltip.tsx` draws them, for `El::help`: words alone, or a name
/// its row cut short. One with keycaps is a [`Tip`], whose padding differs.
pub fn help_look(look: &Look) -> HelpLook {
    HelpLook::system(look.dark)
        // Rune blurs nothing behind these, so on glass the veil is laid on the sheet.
        .fill(over(look.c.popover, look.tab()))
        .ink(look.var("--popover-foreground"))
        .ring(1.0, look.c.border)
        .radius(radius::MD)
        // The ring is inside both, where CSS lays its border outside.
        .padding(13.0, 7.0)
        .font(type_::XS)
        // The words' width, not the box's.
        .max_width(Some(320.0 - 26.0))
        .gap(6.0)
        .margin(0.0)
        .delay(0.0)
        .on_focus(true)
        .shadows(SHADOW_XS)
        .keycaps(look.c.muted, look.c.muted_foreground, type_::medium(type_::XS), false)
        .keycap_shape(20.0, 4.0, radius::SM, 4.0, 6.0)
        .keycap_icon(keys::arrow)
        .keycap_icon_size(12.0)
        .fade(0.15, 0.15, 0.95)
        .side(Side::Top)
}

/// How long a pointer rests before the browser shows a `title`.
const TITLE_DELAY: f64 = 0.7;

/// What React writes in `title=`: [`El::help`] for a resting pointer alone. On
/// the control itself, the keyboard reaching it would open one too.
pub fn title(e: El, words: impl Into<String>) -> El {
    let over = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .help(words)
        .help_delay(TITLE_DELAY);
    e.child(over)
}

const fn drop(y: f32, blur: f32, spread: f32, alpha: f32) -> rune::Shadow {
    rune::Shadow {
        x: 0.0,
        y,
        blur,
        spread,
        color: Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: alpha,
        },
        inset: false,
    }
}

/// Tailwind's own, for the few places React names them rather than a token.
pub const SHADOW_2XS: [rune::Shadow; 1] = [drop(1.0, 0.0, 0.0, 0.05)];
pub const SHADOW_XS: [rune::Shadow; 1] = [drop(1.0, 2.0, 0.0, 0.05)];
pub const SHADOW_SM: [rune::Shadow; 2] = [drop(1.0, 3.0, 0.0, 0.1), drop(1.0, 2.0, -1.0, 0.1)];
pub const SHADOW_MD: [rune::Shadow; 2] = [drop(4.0, 6.0, -1.0, 0.1), drop(2.0, 4.0, -2.0, 0.1)];
pub const SHADOW_LG: [rune::Shadow; 2] = [drop(10.0, 15.0, -3.0, 0.1), drop(4.0, 6.0, -4.0, 0.1)];

/// `animate-in` on what React unmounts whole, and so never animates out: `t`
/// over 150ms of CSS's `ease`.
pub fn animate_in(e: El, t: Transition) -> El {
    let ease = Curve::tween(0.15, Easing::EASE);
    e.transition(Transition::asymmetric(t, Transition::none()))
        .transition_motion(ease, Anim::INSTANT)
        .animated_changes()
}

/// Lets `e` move under the window's own `instant_changes`, while what it holds by
/// now still lands at once, bar what is let move itself. Rune fades and springs
/// whatever is let move, so this goes only on what the React app moves.
pub fn moves(e: El) -> El {
    let mut e = e.animated_changes().child_exit_motion(Anim::INSTANT);
    let held = std::mem::take(&mut e.children);
    let still = |c: El| match c.cold.animated_changes {
        true => c,
        // Not `instant_entrances`, which what is further down could not undo.
        false => c.instant_changes().transition(Transition::none()),
    };
    e.children = held.into_iter().map(still).collect();
    e
}

/// A CSS `box-shadow` list, as [`Look::shadow`] answers one.
pub fn shadows(e: El, layers: impl IntoIterator<Item = rune::Shadow>) -> El {
    layers.into_iter().fold(e, |e, s| e.box_shadow(s))
}

/// Takes the room left over.
pub fn grow() -> El {
    el().grow(1.0)
}
