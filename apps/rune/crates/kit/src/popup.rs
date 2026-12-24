use rune::{Align, El, Side, Transition, Tx, el};
use ui_theme::{fade, radius};

use crate::{Layer, Look, SHADOW_MD, headless, popover_surface, shadows};

/// `DropdownMenuContent` round rows the caller draws, for a menu holding more
/// than [`crate::Menu`]'s lines do: a search, a face, a machine's own icon.
///
/// `body` is the menu itself, sized and padded; its rows are [`popup_row`]s.
pub struct Popup {
    pub key: String,
    /// What it hangs under.
    pub anchor: String,
    /// What takes focus back as it closes, where that is not the anchor.
    pub trigger: Option<String>,
    pub align: Align,
    pub gap: f32,
}

impl Popup {
    pub fn build<S: 'static>(
        self,
        look: &Look,
        layer: &mut Layer,
        body: El,
        close: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        layer.push(
            el().key(format!("{}/scrim", self.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden(),
        );
        let surface = shadows(popover_surface(look, body), SHADOW_MD)
            .key(self.key)
            .role("menu")
            .radius(radius::LG)
            .box_shadow(rune::Shadow {
                spread: 1.0,
                color: fade(look.c.foreground, 0.1),
                ..Default::default()
            })
            .transition(Transition::opacity())
            .modal_tx(true, close)
            .focus_return(self.trigger.as_ref().unwrap_or(&self.anchor))
            .anchored_fit(self.anchor, Side::Bottom, self.align, self.gap);
        layer.push(surface);
    }
}

/// One row of a [`Popup`], lit while the pointer or the keys are on it. Set
/// `picked` on a row that is one of a choice.
pub fn popup_row(look: &Look, key: &str, name: &str, picked: Option<bool>, disabled: bool, row: El) -> El {
    let mut item = headless::MenuItem::new(key, name).disabled(disabled).visual(row);
    if let Some(on) = picked {
        item = item.radio(on);
    }
    item.build_menu_item(key.to_string(), picked == Some(true))
        .focus_highlight(look.var("--accent"))
}
