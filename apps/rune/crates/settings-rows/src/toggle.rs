use rune::{El, Icon};
use ui_base::fade;
use ui_base::kit::{Button, Look, Size, Variant};

/// Green while on, an outline while off.
fn tone(look: &Look, button: Button, on: bool) -> El {
    let c = &look.c;
    let e = if on {
        button
            .variant(Variant::Ghost)
            .ink(c.accent_add)
            .build(look)
            .fill(fade(c.accent_add, 0.15))
            .hover_fill(fade(c.accent_add, 0.25))
    } else {
        // The glyph stays quiet on hover, where the label comes forward.
        button
            .variant(Variant::Outline)
            .muted()
            .icon_ink(c.muted_foreground)
            .build(look)
    };
    e.checked(on)
}

/// A chip that is a switch, its label the same either way. Chain `.on_press(…)`.
pub struct ToggleChip {
    key: String,
    on: bool,
    icon: &'static Icon,
    label: String,
    tip: Option<String>,
}

impl ToggleChip {
    pub fn new(key: impl Into<String>, icon: &'static Icon, label: impl Into<String>, on: bool) -> ToggleChip {
        ToggleChip {
            key: key.into(),
            on,
            icon,
            label: label.into(),
            tip: None,
        }
    }

    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub fn build(self, look: &Look) -> El {
        let button = Button::new(self.key).icon(self.icon).label(self.label).size(Size::Sm);
        let e = tone(look, button, self.on).pl(8.0);
        match self.tip {
            Some(tip) => e.help(tip),
            None => e,
        }
    }
}

/// A [`ToggleChip`] with its icon alone, for a row with no room for the label:
/// the tooltip says what it does. Chain `.on_press(…)`.
pub struct IconToggle {
    key: String,
    on: bool,
    icon: &'static Icon,
    tip: String,
    disabled: bool,
    small: bool,
}

impl IconToggle {
    pub fn new(key: impl Into<String>, icon: &'static Icon, tip: impl Into<String>, on: bool) -> IconToggle {
        IconToggle {
            key: key.into(),
            on,
            icon,
            tip: tip.into(),
            disabled: false,
            small: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 28px rather than 32.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn build(self, look: &Look) -> El {
        let button = Button::new(self.key)
            .icon(self.icon)
            .name(self.tip.clone())
            .size(if self.small { Size::IconSm } else { Size::Icon })
            .disabled(self.disabled);
        let e = tone(look, button, self.on).radius(ui_base::radius::LG);
        // A disabled button takes no pointer, so React's opens no tooltip either.
        if self.disabled { e } else { e.help(self.tip) }
    }
}
