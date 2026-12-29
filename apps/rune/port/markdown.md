# markdown

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The markdown renderer for assistant text and documents: GFM, code fences, tables, links, file-path detection, local images and video. It also holds the shared path and mention parsing.

**Commands and events.**
- No direct invokes in `Markdown.tsx`; media loads go through the media part.
- `openUrl` from the Tauri opener plugin (app-only, needs native code).
- File links call `openPath` (docs/files) or `openFile`, which uses `list_open_apps` `(app)` and `open_in_app` `(app)`.

**Needs.**
- code: the shared highlighter for fences and the code theme pair.
- media: `ProofImage`, `ProofVideo`, `ImageGallery`, message viewer.
- files and docs: open a path at a line.
- browser and shell: `setLinkOpener` sends a link to Dray's browser.
- kit: button, alert dialog, tooltip.
- wire: `qualify`, `displayPath`, `serverOfSession`.

**Cases to match.**
- CommonMark plus GFM (Streamdown): tables, task lists, strikethrough, autolinks, raw HTML that is then sanitised. Block margins are stripped on the first and last child.
- All headings, paragraphs, lists, quotes and cells are chat size; headings keep weight. h1/h2 margin 16 top and 8 bottom; h3 12 and 6.
- Raw HTML such as `<a href="#">` around a badge image (Greptile) must render; unsafe tags are removed.
- A blocked or unresolvable link keeps its text only. Never print "[blocked]".
- Links are primary colour, underlined, weight medium. A written-out URL may break anywhere; word links wrap between words.
- Click opens in Dray's browser; ⌘-click (Ctrl) opens the system browser. `LinkDialog` is mounted but nothing raises it now (`openLink` never asks).
- `LinkDialog`, if built: full URL in a mono box (max 128px, scrolls), Copy, Cancel, System browser, Open in Dray (focused, Return).
- Bare hosts link too (`example.com/x`, `localhost:3000` over http). File names, emails, versions and code are left alone.
- Code fence: bordered box, 6px radius, no language header. Copy button only, top right, visible only while hovering that block. No line numbers. Long lines scroll inside the block.
- A growing fence highlights only after 150ms without growth. Finished lines stay coloured and new lines are plain.
- Inline code is mono 14px and breaks anywhere. A path alone inside inline code opens, and its text stays as written.
- Table: no outer box, header bottom rule, faint row rules, cells top aligned, each column capped at 448px, only long words break. A wide table scrolls sideways with a thin bar shown on hover; a narrow one fills the width.
- Table copy: a 24px icon appears at top right on table hover. Click copies Markdown. Hovering opens Markdown, CSV and TSV. A check shows for 2s. Pipes are escaped; CSV and TSV quote only when needed.
- Paths in assistant prose become `@name:12` in mention colour, full path on the tooltip. A written link `[label](/path)` keeps its label and link styling. Paths inside fences or real links stay text.
- Path rules (port `filePath.test.ts` as is): absolute needs two segments and no `//`; relative needs a file extension starting with a letter; no hostnames, `@scope` or `~`; a path cut by a space is dropped, not halved.
- Locators `:12`, `:12:5`, `:L12`, `#L12`, `:12-20` stay in the link text and set the line.
- Relative paths resolve against the session cwd. With no cwd they are inert coloured text.
- File link: underline only on hover. It sits inside clickable rows and must not toggle them. Enter and Space work. ⌘-click opens the editor, local sessions only.
- A named picture or video also draws below the link (`@shot.png`, `@/abs/demo.mp4`).
- A local markdown image (`![](/a.png)`, relative, `file:///`) loads from disk; with no cwd or a failed load, its alt text shows in muted. `~` and `$HOME` sources are not local.
- Consecutive image-only paragraphs become one wrapping row (6px gap). An image in a sentence or a link stays inline (badges).
- Only assistant messages link paths. Issue and PR bodies must not. Documents (`"written"`) convert author links (`guide.md`, `docs/`) and local images but leave prose alone.
- Long prose must never widen the transcript; unbroken strings wrap.
- Streaming mode draws unfinished constructs as prose without flicker. Identical text is not re-parsed.
- `MarkdownDoc`: split at top-level headings outside fences, draw 2 sections then 2 per tick, 16px between. Do not split when there is front matter, a reference definition or an HTML line.
- `changelogInline` handles only code, bold and links.

**Snapshots.**
- `prose`: headings, lists, task list, quote, inline code, links.
- `fences`: rust, ts, diff, unknown language, one streaming.
- `table-wide`: scrolling table with a long cell and the copy menu.
- `paths`: absolute, relative with line, written link, path in code, no-cwd case.
- `images`: row of four, badge in a heading, missing local file.
- `blocked-link`: `href="#"` badge and bare relative link.

**Hard in a native toolkit.**
- A markdown engine with tolerant streaming parse and an HTML subset (sanitised raw HTML is real input).
- Rich inline layout: inline images, links, chips and video inside a paragraph.
- Table auto layout with a per-column cap.
- Selection and copy across blocks.
