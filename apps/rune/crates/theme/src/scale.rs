//! Sizes that no palette changes: type, radii and the shell's own geometry.

use rune::TextStyle;

/// `@theme`'s type scale (App.css). A component names one of these, never a size.
pub mod type_ {
    use super::TextStyle;

    /// WebKitGTK, today's app on Linux, drops the fraction of a line's height.
    /// WebKit on a Mac and Chromium on Windows keep it.
    const WHOLE: bool = cfg!(target_os = "linux");

    /// How tall a line set to `height` is drawn: whole points on Linux.
    pub const fn line(height: f32) -> f32 {
        if WHOLE { height as u32 as f32 } else { height }
    }

    const fn style(size: f32, ratio: f32) -> TextStyle {
        TextStyle {
            line_height: line(size * ratio),
            ..TextStyle::new(size, 400.0)
        }
    }

    /// Transcript prose, headings and list items alike.
    pub const CHAT: TextStyle = style(15.0, 1.65);
    pub const CODE: TextStyle = style(14.0, 1.6).mono();
    pub const TOOL: TextStyle = style(13.0, 1.55);
    /// Everything outside the transcript.
    pub const UI: TextStyle = style(13.0, 1.4);
    pub const PROMPT: TextStyle = style(15.0, 1.5);
    /// Tailwind's `text-xs` and `text-[11px]`, for times, badges and keycaps.
    pub const XS: TextStyle = style(12.0, XS_LINE);
    pub const TINY: TextStyle = style(11.0, 1.4);
    /// `calc(1 / .75)` comes to a hair under 16, which WebKitGTK then drops to 15.
    const XS_LINE: f32 = if WHOLE { 1.333 } else { 16.0 / 12.0 };
    /// The line of Tailwind's `text-2xl`, whose ratio is the same.
    pub const XXL_LINE: f32 = if WHOLE { 31.0 } else { 32.0 };
    /// Tailwind's own `text-sm`, `text-base` and `text-lg`, where a component still names one.
    pub const SM: TextStyle = style(14.0, 20.0 / 14.0);
    pub const BASE: TextStyle = style(16.0, 1.5);
    pub const LG: TextStyle = style(18.0, 28.0 / 18.0);

    pub const fn medium(s: TextStyle) -> TextStyle {
        TextStyle { weight: 500.0, ..s }
    }

    pub const fn semibold(s: TextStyle) -> TextStyle {
        TextStyle { weight: 600.0, ..s }
    }
}

/// Corner radii, off `--radius: 0.625rem`.
pub mod radius {
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 10.0;
    pub const XL: f32 = 14.0;
    pub const XXL: f32 = 18.0;
    /// The raised cards the window is made of (`Sheet` in AppShell.tsx).
    pub const SHEET: f32 = 8.0;
}

/// The window's geometry (`AppShell.tsx`, `Sidebar.tsx`, `Chat.tsx`).
pub mod shell {
    /// `--titlebar-h`.
    pub const TITLEBAR: f32 = 36.0;
    /// `--traffic-lights-w`: what a Mac's window buttons take of the titlebar's left.
    pub const TRAFFIC_LIGHTS: f32 = 78.0;
    /// The frame's strip right of and below the sheet, and left of it while the sidebar is shut.
    pub const EDGE: f32 = 8.0;
    /// Between the sheet and a panel beside it.
    pub const GAP: f32 = 6.0;
    pub const SIDEBAR_MIN: f32 = 240.0;
    pub const SIDEBAR_DEFAULT: f32 = 240.0;
    /// The sidebar as icons alone.
    pub const SIDEBAR_RAIL: f32 = 56.0;
    pub const PANEL_MIN: f32 = 320.0;
    pub const PANEL_DEFAULT: f32 = 512.0;
    /// The transcript's and the composer's column.
    pub const COLUMN: f32 = 768.0;
}
