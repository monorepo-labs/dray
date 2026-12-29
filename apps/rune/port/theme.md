# theme

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Five palettes times light/dark/system, the semantic colour tokens, type and radius scales, shadows, window glass, and page zoom. Source of truth is `App.css`.

**Commands and events.** No server commands. Native calls: set the window appearance, set zoom, watch OS appearance, know fullscreen.

**Needs.** base (stored preferences, chords); kit (swatch focus and tooltips).

**Cases to match.**
- Order: Dray (`default`), Catppuccin, Cobalt2, One Dark Pro, Gruvbox. Cobalt2 and One Dark Pro are dark only.
- Stored keys `ade.theme`, `ade.mode`; default is `default` + dark; an unknown id reads as `default`.
- The mode is stored as chosen; a dark-only theme draws dark without overwriting it.
- ⌘⌥T cycles themes. ⌘⌥L flips what is on screen and does nothing on a dark-only theme.
- The OS appearance is watched only in System. The window appearance is pinned to the resolved mode, or left to the OS only for System on a theme with light.
- Glass: macOS windowed is translucent except Default dark (on trial). Linux and Windows are always opaque. Fullscreen drops vibrancy, and light is always flat.
- Radius: sm 6, md 8, lg 10, xl 14, 2xl 18.
- Text size/line: chat 15/1.65, code 14/1.6, tool 13/1.55, ui 13/1.4, prompt 15/1.5. Fonts Geist and Geist Mono.
- Titlebar 36px; traffic-light space 78px.
- Scrollbar 8px, thumb = border colour, hover muted-foreground 40%. Overlay scrollbars show only on hover.
- Dark default: background oklch(.145), foreground .985, card .3, raised .25, muted .36, user bubble oklch(.562 .17 252).
- Light default: background .965, card .99, muted .92, foreground .22, primary oklch(.65 .17 250) but filled buttons use .28.
- `button-primary` differs from `primary` only in Default light.
- Semantic accents exist per mode: command, mention, issue, session, thinking, destructive, add, merged, merge (GitHub green, used only by Merge).
- Surfaces on glass are veils (translucent washes) with blur behind floating frames; flat windows use the solid colours.
- Focus ring is the `ring` colour at 50%.
- Shadows: `shadow-button` only on filled controls; `shadow-surface` is none in dark.
- Non-default dark themes colour the user bubble with the break-card colour and use deeper tag colours.
- Shimmer 2s linear; subtask spin 0.9s in 6 steps; reduced motion stops the shimmer.
- Swatches: radio group, 48px (compact 32), gap 12 (8), selected 2px ring at 2px offset, one Tab stop, arrows/Home/End move and select. Each swatch draws its own theme's backdrop.
- Zoom steps 0.5, 0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2, 2.5, 3; stored as `ade.zoom`; an out-of-range value reads as 1; applied at launch. Browser native views need a re-layout after a zoom.

**Snapshots.**
- `tokens-default-dark`, `tokens-default-light`: every token as a chip with sample text.
- `tokens-all-palettes`: the five palettes side by side.
- `swatches`: selected and keyboard-focused states.
- `flat-vs-glass`: the same frame both ways.
- `zoom-150`.

**Hard in a native toolkit.** `oklch` and `color-mix` must be computed. Backdrop blur, macOS vibrancy with a `body` hole, inset seam shadows and gradient shimmer text. `apps/rune/crates/theme` already exists (not reviewed beyond its header) and reads colours out of `App.css` at startup; check it against the cases above before writing anything.
