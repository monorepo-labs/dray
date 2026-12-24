//! The measures and colours of a description that names an upload, set on Rune's own
//! Markdown: `ui-markdown` has no way yet to draw an upload in a link's place.

use rune::TextStyle;
use rune_kit_core::markdown::MarkdownStyle;
use ui_base::theme::Theme;
use ui_base::{fade, radius, type_};

/// Those of a reply.
pub fn style(look: &Theme) -> MarkdownStyle {
    let c = &look.c;
    let mut s = MarkdownStyle::neutral(look.dark)
        .text(c.foreground)
        .muted(c.muted_foreground)
        .link(c.primary)
        .link_underline(c.primary)
        .body_font(type_::CHAT)
        .strong_weight(600.0)
        .paragraph_margin(8.0, 8.0)
        .list(24.0, 4.0)
        .inline_code_bg(c.muted)
        .inline_code_pad(4.0)
        .inline_code_font(type_::CODE.size / type_::CHAT.size, 400.0)
        .code_block(fade(c.muted, 0.3), c.border)
        .code_block_radius(radius::SM)
        .code_block_padding(12.0, 10.0)
        .code_block_font(TextStyle {
            line_height: 20.0,
            ..type_::CODE
        })
        .code_block_text(ui_code::plain(look))
        .code_margin(8.0, 8.0)
        .syntax_theme(ui_code::syntax(look))
        .quote(c.border, 2.0, 12.0, c.muted_foreground)
        .rule(c.border)
        .heading_color(c.foreground);
    for level in 1..=6 {
        let (top, bottom) = if level < 3 { (16.0, 8.0) } else { (12.0, 6.0) };
        s = s
            .heading_font(level, type_::semibold(type_::CHAT))
            .heading_margin(level, top, bottom);
    }
    s
}
