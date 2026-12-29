# kit

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The shared controls: buttons, menus, dialogs, inputs, tooltips, keycaps, segmented picks, the composer's list popup, drag-reorder and a few small behaviours.

**Commands and events.** Only `note_typing` (`lib/typing.ts`).

**Needs.** theme (tokens); base (chords for keycaps and hotkeys); icons (chevrons, check, search, arrows).

**Cases to match.** (px at 100% zoom)
- Button variants: default (filled, shadow, hover 90%), outline (card fill, border), secondary (surface shadow), ghost (no fill until hover), destructive (red 10% fill, 20% hover; dark 20/30).
- Button sizes: default h32 px10 gap6 r10, 14 medium, icon 16; xs h24 px8 r8 12, icon 12; sm h28 px10 r8 12.8, icon 14; icon 32; icon-xs 24; icon-sm 28.
- Button states: hand cursor, 3px focus ring plus ring border, moves down 1px when pressed (not menu triggers), disabled 50% and no events.
- Dialog: max 400 wide, padding 20, gap 16, r14, border, popover plus blur, scrim 50%, fade and 95% zoom. Close cross 16px at top/right 20. Title 13 medium, description 13 muted, header gap 6.
- A dismissible dialog's scrim lightens on hover (48%, dark 40%, 250ms) and closes on click or Escape; a non-dismissible one does neither.
- Alert dialog: no cross, scrim click does not close, focus starts on Cancel, buttons small, right aligned with gap 8, destructive action solid red and rightmost.
- Alert box: r10, border, px10 py8, 14, optional 16px icon column, popover plus blur.
- Dropdown menu: r10, padding 4, 1px ring at 10% foreground, shadow, blur, min 128, width of trigger unless set, 4 below, start aligned, 100ms fade/zoom/slide, scrolls when too tall.
- Menu item: px6 py4, r8, 14, gap 6, icon 16; accent fill on focus; destructive red with red 10% fill; disabled 50%.
- Check and radio items keep 32px on the right with the check 8 from the edge. Label 12 medium muted. Separator 1px, 4 above and below, full bleed.
- Submenus open in their own layer (not clipped by the parent), chevron at right, min 96.
- Context menu: same frame at the pointer; icons 14; items and submenus only.
- Input: h32, r10, 1px input border, px10, 14, muted placeholder, 3px focus ring, disabled and invalid states, faint fill in dark.
- Kbd: h20, min-width 20, r6, muted fill, 12 medium muted, icon 12, group gap 4. Arrows are drawn as icons, not font glyphs.
- Keycaps come from the live shortcut store; an unbound id draws nothing at all.
- Spinner: 16px, stroke 2, track at 20%, a 15% round-capped arc, one turn per 0.4s, centred so it does not wobble.
- Switch: 28x16, padding 1, thumb 14 travels 12; on = primary, off = muted-foreground 30%; thumb in background colour.
- Tooltip: opens with no delay, 6 from the trigger, no arrow, px12 py6, 12, r8, border, blur, max 320. Left or right padding 6 when a keycap is on that side. Keyboard focus opens it only when the focus is visible, so a closing menu does not leave one up.
- Truncated text (1 or 2 lines) has a tooltip only while actually cut, measured when it would open.
- Tab button: px8 py4 r8 13; active soft fill; inactive muted; keyboard focus 2px inset outline, no system blue.
- Segmented: pill track with 2px padding, equal-width segments px8 py4, one thumb sliding 200ms (none with reduced motion), pressing must not take focus from an editor.
- Icon toggle: r8 track, 2px padding and gap, segments p4 r6, icon 14 stroke 1.5, active raised thumb, optional tooltip on the left.
- List group header: full width, px12 py6, chevron 14 rotating 90, medium label, tabular count (no count until its rows are loaded), 6 between groups, no fill. Repo pill: name only (not owner), max 160, menu 256 wide.
- Page search: h44, px12, 16 icon, borderless field; ⌘⇧F selects all only while the page is shown; Escape clears without blurring; "Esc" cap when focused with text, chord cap when not.
- Picker list (composer): never takes focus. Rows 32, px8, gap 8, r10, 13; seven rows then scroll with no scrollbar (232, bare 224); frame r14 with strong hairline; opens above the card, below when bare, 6 gap.
- Picker list states: three skeleton rows while loading with nothing; one-line note when empty; nothing drawn otherwise. Hint row "↑↓ navigate, ⏎ select" (plus "⌘⏎ add another"), only with rows.
- Picker list behaviour: hover moves the one selection, and only if the pointer really moved; keyboard scroll keeps the row inside the padding and never scrolls what is behind.
- Picker groups: 8 apart; a dotted rule follows only a labelled group.
- Pick target row: h36, bottom border, truncating title with chevron, radio menu at least 224 wide, still shows a pick that is no longer an option.
- Rail pop: on the icon rail a card becomes a button at the foot, popover to the right, end aligned, 8 gap, with a tooltip.
- Drag reorder: 4px dead zone, neighbours slide, leading edge past a midpoint swaps, clamped to the list, auto-scroll within 24px at 8 per frame, 12px past the far edge means dragged out. No move on cancel or if the list changed. Order holds until the write answers. A drag on a clickable item swallows the click.
- Copy confirmation lasts 1600ms and marks only the copied item; a failed write shows nothing. Page search debounce 300ms, clearing is instant. Shared clock ticks every 10s and redraws only when the text changes.
- Escape goes to the innermost thing first; the app's fallback runs only for a bare, unhandled one.
- Window focus is the window's, not a view losing focus to a menu.
- Keyboard focus inside a row shows its hover actions (`keyFocus.ts`).
- List continuation in a text box: carries the bullet or next number, renumbers below, an empty item removes its marker (13 tests in `list.test.ts`). Typing note: at most one per session per 15s.
- Confetti: 44 pieces from the element's centre in an upward cone, five colours, gravity .28, drag .985, fade .012 per frame; none with reduced motion.
- Stripes: 2px lines every 6px that the pointer plucks as springs (fixed 60Hz steps, ±28px), still under reduced motion.

**Snapshots.**
- `kit-buttons`: every variant and size, with hover, focus, disabled.
- `kit-menus`: dropdown with submenu, check, separator, destructive; context menu.
- `kit-dialogs`: dialog, non-dismissible, alert with destructive action.
- `kit-fields`: input states, switch, segmented, icon toggle, spinner.
- `kit-tooltips`: text, text with keys, truncated text.
- `kit-picker`: rows, loading, empty note, bare.
- `kit-lists`: list group, tab buttons, page search, pick target.
- `kit-drag`: item mid-drag with neighbours moved.

**Hard in a native toolkit.** Backdrop blur; entry and exit animations; measuring whether text is cut; focus-visible versus pointer focus; submenu layering. Canvas effects (stripes, confetti). Video first-frame painting (`useFirstFrame`) is a browser workaround; a native player needs only a poster frame. Rune has pieces to start from: `rune-kit-core` overlays (dialog, popover, menu, popup_list, hover_card), controls (switch, segmented, text_input, shortcut_recorder, copy_button), shell (reorder), and `El::help` / `help_keys` / `Cx::help_look` for tooltips. Not checked for metric fit.
