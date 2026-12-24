use ui_base::rune::{Color, El, row, text};
use ui_base::theme::Theme;
use ui_base::type_;

use crate::pr::Tone;

/// Git's added and removed lines, `+12 −3`, in the one pair of colours the app
/// uses for them. A side with none draws nothing. `Counts.tsx`.
pub fn counts(look: &Theme, added: u32, removed: u32) -> El {
    let part = |s: String, ink| text(s).font(type_::UI.mono()).color(ink);
    // U+2212, not a hyphen: it matches the plus's weight and width.
    let gap = if added > 0 && removed > 0 { " " } else { "" };
    row()
        .children((added > 0).then(|| part(format!("+{added}{gap}"), look.c.accent_add)))
        .children((removed > 0).then(|| part(format!("−{removed}"), look.c.destructive)))
}

/// The colour a pull request's state is written in.
pub fn tone_ink(look: &Theme, tone: Tone) -> Color {
    match tone {
        Tone::Ready => look.c.accent_add,
        Tone::Blocked | Tone::Pending => look.c.accent_command,
        Tone::Conflict => look.c.destructive,
        Tone::Neutral => look.c.muted_foreground,
    }
}
