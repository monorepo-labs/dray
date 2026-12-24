//! The React app's `components/ui`, drawn with Rune.
//!
//! Behaviour — focus, keys, dismissal, roles — comes from Rune's own unstyled
//! primitives (`rune_kit_core::headless`); every size and colour here is
//! `components/ui`'s. A widget takes the [`Look`] and answers an [`El`]; the
//! caller chains its own `.on_press(…)`. Anything floating is pushed onto the
//! window's layer, so it is never clipped by what it hangs off.

mod alert;
mod brand;
mod bullets;
mod button;
mod chip;
mod confetti;
mod dialog;
mod field;
mod frame;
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
mod tabs;
mod typing;
mod work;

pub use alert::alert;
pub use brand::{brand_cards, brand_heading, brand_indent, brand_tiles};
pub use bullets::continue_list;
pub use button::{Button, Size, Variant};
pub use chip::{ChipTask, opens_menu, task_chip, task_chip_menu};
pub use confetti::{Paper, burst_confetti, confetti_layer};
pub use dialog::{Dialog, in_dialog};
pub use field::{FieldState, input, input_box, kbd, spinner, switch};
pub use frame::{CONTROLS_TRAIL, tall_sheet};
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
pub use shimmer::shimmer;
pub use tabs::{pill_segmented, segmented, tab_button};
pub use typing::{RENEW, Typing};
pub use work::{fold_chevron, todo_list};

use list::TABULAR;
use rune::{Anim, Color, Curve, Easing, El, HelpLook, Side, Transition, el};
pub use rune_kit_core::headless;
use ui_theme::{Theme, fade, radius, type_};

/// Floating things over the page, in the order they stack.
pub type Layer = Vec<El>;

/// The theme every widget is drawn from.
pub type Look = Theme;

/// Tailwind's `backdrop-blur-xl` is 24px of CSS blur, whose radius is one sigma.
const POPOVER_BLUR: f32 = 24.0;

/// A popover's surface: the fill, and the blur its veil needs to be read over.
pub fn popover_surface(look: &Look, surface: El) -> El {
    let fill = look.c.popover;
    let surface = surface.fill(fill);
    // Flat palettes fill it solid, where a blur would cost a pass and show nothing.
    if fill.a < 1.0 {
        surface.backdrop_blur(POPOVER_BLUR)
    } else {
        surface
    }
}

/// What `transition-colors` and `transition-transform` run on.
pub(crate) const fn css_transition() -> Curve {
    Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0))
}

/// The 3px ring a focused control wears, at half the ring colour.
pub fn focus_ring(look: &Look, e: El) -> El {
    e.focus_ring(3.0, 0.0, fade(look.c.ring, 0.5))
}

/// Tooltips as `tooltip.tsx` draws them. Set on a control with `El::help`.
pub fn help_look(look: &Look) -> HelpLook {
    HelpLook::system(look.dark)
        .fill(look.c.popover)
        .ink(look.var("--popover-foreground"))
        .ring(1.0, look.c.border)
        .radius(radius::MD)
        .padding(12.0, 6.0)
        .font(type_::XS)
        .max_width(Some(320.0))
        .gap(6.0)
        .delay(0.0)
        .on_focus(true)
        .shadows(SHADOW_XS)
        .keycaps(look.c.muted, look.c.muted_foreground, type_::medium(type_::XS), false)
        .keycap_shape(20.0, 4.0, radius::SM, 4.0, 6.0)
        .side(Side::Top)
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

/// A tooltip of keycaps and no words, for a control whose label already says
/// what it does. None at all for a shortcut the reader unbound.
pub fn help_only_keys(e: El, caps: &[String]) -> El {
    // `help_keys` adds caps to words alone, so they go in as Rune stores them.
    let text: String = caps.iter().flat_map(|cap| ["\u{1f}", cap]).collect();
    if text.is_empty() { e } else { e.help(text) }
}

/// `animate-in` and `animate-out`: 150ms each way.
pub const ANIMATE: rune::SpringPair = rune::SpringPair::new(rune::Spring::new(0.15, 0.0), rune::Spring::new(0.15, 0.0));

/// `animate-in` on what React unmounts whole, and so never animates out: `t`
/// over 150ms of CSS's `ease`.
pub fn animate_in(e: El, t: Transition) -> El {
    let ease = Curve::tween(0.15, Easing::EASE);
    e.transition(Transition::asymmetric(t, Transition::none()))
        .transition_motion(ease, Anim::INSTANT)
}

/// A CSS `box-shadow` list, as [`Look::shadow`] answers one.
pub fn shadows(e: El, layers: impl IntoIterator<Item = rune::Shadow>) -> El {
    layers.into_iter().fold(e, |e, s| e.box_shadow(s))
}

/// Takes the room left over.
pub fn grow() -> El {
    el().grow(1.0)
}
