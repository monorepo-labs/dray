# code

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Highlighted code and diffs: edit diffs, ranged-read slices, Codex unified diffs, fence highlighting and code theme choice.

**Commands and events.** None.

**Needs.**
- theme: app theme and light/dark mode.
- base: local storage, `format`.
- tools: `shortenPath`.

**Cases to match.**
- Edit diff is unified, wraps, has no file header, 6px radius frame with a 60% border. The repo view asks for split plus horizontal scroll with linked columns.
- Sides: `old_string`/`new_string` or pi's `oldText`/`newText`; `edits[]` joined; `content` or `new_source` alone is an all-added new file.
- `+N -M` come from the same diff hunks that are drawn. A fragment without a trailing newline can read +3 -1 for two appended lines; match that.
- Unified-diff counting skips `+++`/`---` only before the first hunk.
- Read view: only reads with `offset` or `limit`. Gutter starts at `offset`. Max height 384px, scrolls, wraps.
- Strip `cat -n` prefixes only when every non-blank line has one.
- Fallback while grammar or theme loads is plain readable text, same padding and leading, so only colour arrives late. Diff fallback tints `-` red and `+` green. Never a blank box.
- `FileEdits`: one edit draws the diff only, no header. Several edits get one row each (path shortened to two segments, chevron, closed). Row disabled with no diff.
- Line colours: `@@` thinking accent, file headers faint, `+` add, `-` destructive, context muted. Empty lines keep their height.
- Themes are light/dark pairs. Picker: auto, pierre, github, vitesse, one, material, rose-pine, catppuccin, nord, night-owl, gruvbox, tokyo-night, solarized. Stored as `ade.codeTheme`; unknown id falls back.
- `auto` follows the app theme: catppuccin, gruvbox, one-dark-pro to one, cobalt2 to night-owl, everything else Pierre. Changing theme or mode repaints mounted views.
- Fence tags are language ids (`typescript`, `rust`), not file extensions. Unknown tag draws plain.
- Language for files comes from the extension. Preloaded: ts, tsx, js, jsx, python, json, css, html, markdown, yaml, bash, rust, go, sql, toml; the rest load on demand.
- Cache highlights by full path plus content, never by file name. Fence cache key is the whole text, capped at 500.
- Highlighting never blocks the UI thread for a large file (the whole file is tokenised, not just the change). The app uses 2 workers, started on the first code view.

**Snapshots.**
- `diff-edit`: an edit with context, light and dark.
- `diff-new-file`: all additions.
- `diff-split`: repo-view mode.
- `read-range`: gutter starting at 420.
- `codex-edits`: two-file patch.
- `themes`: one snippet in every pair.

**Hard in a native toolkit.**
- Replacing Shiki and `@pierre/diffs`: TextMate grammars with those theme names (syntect or tree-sitter give different colours), intraline emphasis, "N unmodified lines" bars, split view. I did not read the library's own visual defaults; compare against the running app (`demo/code-render.html`).
