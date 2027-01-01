# Parts

Every screen and behaviour of the React app (`apps/desktop/src`), and the crate that has it here. The app was ported in these jobs and is released; work on it goes to `main`. [AGENTS.md](AGENTS.md) says how.

- **A job is one heading below.** It names its crate, what it needs, the React files it replaces and a notes file of cases it must match.
- **Take the whole job, and only its files.** Where two jobs share a crate, each owns the modules in brackets.
- **Keep your own section true.** When you finish something, say so there. When you find a file is in the wrong place, move it and run the check.
- **`node scripts/parts.mjs`** fails if any front-end file has no home or two, and rewrites the line counts. Tests and demos are not counted: port the tests beside the file they test.

"Needs" means the job reads better once that one is merged, not that it must wait. Every part has a stand-in, so any of them builds and draws today.

<!-- totals -->

| | Jobs | React lines |
|---|---|---|
| Wave 1 | 26 | 44,903 |
| Wave 2 | 39 | 50,825 |
| Wave 3 | 24 | 22,304 |
| All | 89 | 118,482 in 558 files |

<!-- /totals -->

## Start here

These hold up the most others, so give them out first: `turns`, `text`, `kit-lists`, `editor`, `prs`, `issue-data`, `settings-rows`, `store-chats`, `pictures`, `store-index`. The chat (`transcript`, `turn-rows`, `tools`, `cards`, `composer`, `pickers`) is the first slice and is being worked on already.

Good first jobs that wait on nobody: `holiday`, `breaks`, `faces`, `icons`, `code`, `term`, `pages`, `desktop`, `shell`.

## Libraries

Both repos are pinned in [Cargo.toml](Cargo.toml) and move together: OpenCode's `packages/desktop/Cargo.toml` names the Rune commit it builds against, and ours must be that one. Otherwise Cargo builds two Runes and their `El` is not ours. OpenCode's desktop is MIT, Rune is MIT, its highlighter Apache-2.0; notices go in [THIRD-PARTY-LICENSES.md](../../THIRD-PARTY-LICENSES.md).

| Library | Use | How it went |
|---|---|---|
| `rune-markdown`, the parser | Replies, documents | `ui-markdown` draws its tree itself: Rune's finished view has no raw HTML, no picture in a link and no cap on a column. |
| `rune-highlights` | Code colours | Finds the tokens. `colours.txt` in `crates/code` says what Shiki would have painted each, in every theme: 96.5% of characters agree on files it was not learnt from. No grammar for reStructuredText, AsciiDoc, Marko and ten rarer ones: those stay plain. |
| `rune-kit-core::diff` | **Not used** | Its folds, bars, stripes, gutter and word marks cannot be made to look like `@pierre/diffs`, so `crates/code` lays out and draws its own rows. |
| `opencode-code-view` | **Not used** | Builds here, but it wraps the view above and fixes a line at 24px, a header at 33 and a fold at 24; `Pal` carries colours, not sizes. Copying it in would buy a change rail Dray does not have. Look again if Dray wants one. |
| `terminal` | The emulator (`term`) | Its `VtCore` alone, without its sessions: `term` feeds it bytes, sends its replies to the shell and draws the grid itself. Its first build fetches Zig and Ghostty's source. |
| `browser-pane`, `browser-policy`, `apps/browser-engine` | The browser (`pages`) | The client is direct and builds. The engine is a CEF program of 128–142 MB, fetched on first use from an address fixed at build time, so we need our own index and signing. What it lacked for Dray is in [our changes to it](crates/pages/engine/README.md). |
| `rune-window`, patched | Rune's windows and keys | Fast typing through IBus on X11 came out in the wrong order. [Our patch](patches/rune-window/README.md) puts it right until Rune does; it goes along with the pin. |
| `rune-runtime`, patched | Rune's frames | A picture drawn again beside a shape or a loop had the whole window walked, for every frame of a bot's face. [Our patch](patches/rune-runtime/README.md) swaps it in place; it goes along with the pin. |
| `rune-media-av`, patched | Videos and their stills | On a Mac the system kept a copy of the last 32 stills Rune drew, up to 8 MB each. [Our patch](patches/rune-media-av/README.md) reads them another way. |
| `session-view` | **Not used** | Its rows, folding and data are OpenCode's own. Nothing in it can be told to draw Dray's. |
| `hex-client` | **Not used** | It is their dictation client. Dray's own engine stays. |

The long versions: [port/terminal-engine.md](port/terminal-engine.md) and [port/browser-engine.md](port/browser-engine.md).

## What moves

Rune eases every change unless told not to, and React's app eases few. So the window lands each change in one frame, and only these move:

- **Kept, as React has them**: menus, dialogs, tooltips, popovers and the picture viewer coming and going; the thumb of a segmented control; switches; the arrow of a fold; hover reveals and colours; send turning into stop; the handoff buttons; reaction badges and the swipe to reply; a chat's end sliding up as it grows; what is dragged (edges, tabs, bots, settings rows) and the sidebar's snap to its rail; notices arriving; the terminal's bar; loops (working, shimmer, faces, downloads); onboarding and the holiday scene.
- **Gone, which React never had**: fades and springs of everything else, such as chats, strips over the composer, panels, titlebar, lists and the pages of Settings; panes springing open, shut or to another task's width; anything still running as the reader goes elsewhere.
- **Gone, though React has them**, since going from place to place is to take one frame: the Issues and Pull requests sheet rising (125 and 200 ms), tabs easing to a new width (150 ms), and the end of their row fading in (200 ms).
- **A frame late before, right in the first now**: what is drawn by its own width (bubbles, the composer's row, issue and pull request rows, tab labels, tables), and the room a scroll bar takes.

`cargo test --workspace switches` goes to every place and page with every part there, and fails if the first frame is not the last.

## Big files more than one job reads

One job owns the file and its line count. The others take what is named here.

| File | Owner | Also |
|---|---|---|
| `App.tsx` | `base` | Everyone: the job table in [port/base.md](port/base.md) says which rows are yours. |
| `hooks/useSessions.ts` | `store-chats` | `store-index`: flags, rename, delete, fork, settle, projects. |
| `components/Sidebar.tsx` | `sidebar-list` | `sidebar-bots`: bot rows, filter, spaces, rail. `shell`: the toggle and gear in the titlebar. |
| `components/SettingsPage.tsx` | `settings` | `settings-extras`: Island, Labs, Breaks. |
| `components/settings/SandboxesSettings.tsx` | `sandboxes` | `sandbox-bases`: base rows, setup, build and log. |
| `components/settings/ServersSettings.tsx` | `servers` | `add-server`: the add and host-key dialogs. |
| `hooks/useTranscription.ts` | `dictation` | `dictation-settings`: `useTranscriptionSettings`, all but the recorder. |
| `components/layout/ViewTabs.tsx` | `tabs` | `splits`: group tabs and dragging one out. |
| `components/chat/EventRow.tsx` | `turn-rows` | `secrets`: `SecretAsked` and `SecretAnswer`. |
| `App.css` | `theme` | `tabs`, `shell`, `markdown`: their own rules in it. |

## Wave 1: what others stand on

Shared crates first. A screen that needs one can start beside it against a stand-in, but its look and behaviour settle here.

### theme

`crates/theme` · needs nothing · [cases](port/theme.md) · 2,492 lines

Palettes, light and dark, type, radii, shadows, glass, zoom. **Done**, bar a look at glass on a real Mac.

- `Theme` reads every token out of `App.css`; `element`, `bubble` and `branded_bubble` read what it sets on an element of its own.
- `App::pick_palette`, `App::pick_mode` and `App::zoom` (`crates/base/src/appearance.rs`) hold the choice. `swatches` is the picker, for `settings` to mount.
- `motion` has the shimmer and the other animations, `Theme::scroll_bar` and `scroll_bar_overlay` the two scroll bars. `Theme::scroll_box(key, viewport)` puts the first beside a box that fills its place, taking its 8px only while there is more to see, as CSS does.
- On glass, lay `Theme::frame_scrim` on the frame's own pieces and never under a sheet. Settings' page does not yet: it fills the whole window with `frame()`.
- Nothing crossfades when the theme changes: React swaps the page in one paint.
- Left, on a Mac's glass: the sidebar's rails mix their ink from `Theme::backdrop`, which is see-through there (use `c.background`); `window.rs` pins the window's appearance where React pins the whole app's (`AppHandle::set_color_scheme`).
- Left everywhere: `Theme::element` and `branded_bubble` run the whole cascade on every call, so keep their answer rather than ask once a row; `motion::shimmer` replaces any shimmer of a part's own; the swatches' focus keys are bare palette names.

Files: `App.css` `hooks/useGlass.ts` `hooks/useTheme.ts` `lib/theme.ts` `lib/zoom.ts`

### base

`crates/base` · needs `wire` `store-index` `store-chats` `theme` `kit-controls` · [cases](port/base.md) · 6,983 lines

The registry, the root and what `App.tsx` decides. **Done**: shortcuts and their rebinding, digit rows, jump badges, opening from a notice, the crash screen, formatters. `App.tsx`'s own jobs are split among the parts by the table in the notes; each owner takes its rows.

- **A shortcut reaches the parts before a focused field.** In order: a digit row, `Part::key_first`, then `Part::key`. One nobody claims goes on to the field, so claim only what is on screen. `pressed` is already false where something covers the shell.
- `Action::Go(Page::NewTask)` is the way to New Task, never `nav.page`: it is what makes a notice still being looked up give way.
- **Ctrl+Q asks to quit on Linux** (`keys::quits`), ahead of everything, from any field and under any page, unless Settings is recording a key. In a terminal it stays the shell's, as Ctrl+W does. `Shortcut::offered` keeps its row off a Mac and Windows.
- Left: dates in the system's own locale in Settings' changelog, Sandboxes and Cloud bots, and in a bot's chat. `store::time` has `day`, `dated` and `clock`; the chat also needs weekday names. On a Mac a shortcut on ⌥ and an accent key (⌥N, ⌥E) records but does not fire: Rune tells only a focused element of that key.

Files: `App.tsx` `main.tsx` `components/CrashScreen.tsx` `hooks/useHotkey.ts` `hooks/useShortcuts.ts` `hooks/useLocalStorage.ts` `lib/shortcuts.ts` `lib/digitChords.ts` `lib/platform.ts` `lib/format.ts` `lib/channel.ts` `lib/openPage.ts`

### wire

`crates/wire` · needs nothing · [cases](port/wire.md) · 821 lines

The one door to every server. **Done**: attach, call and reconnect; routing by server, path or session, with paths qualified both ways; dropping a read; files over each server's `/file` (`file`, `file_now` off the UI's thread, `file_at` for a player), This Mac's too, which refuses all but attachments, recordings and a video `read_file` opened; uploads; asking an old server to restart; whether this machine is offline; the resync folds. `cargo run -p ui-wire --example wire-log` shows it on a scratch server.

What others plug in: `machines` gives it the other servers (`Wire::reach`, `Wire::deliver`); a part answers the app commands it owns (`Wire::answer`), and one takes the server's own calls, `dray browser` first (`Wire::host`); `telemetry` hears failed calls (`Wire::on_failure`). The store has its own folds: nothing uses `ui_wire::resync`.

On Windows going offline mid-run is noticed by a remote call failing: the core's `servers.rs` tells `network::suspect`.

Another server's hello, held errors and send counts are the core's `servers.rs`. Left: it counts into `turns-daily-remote.json`, which the installed app on the same home also writes, and wants a file of Rune's own.

Files: `lib/transport.ts` `lib/network.ts` `lib/resync.ts` `lib/keep.ts`

### kit-controls

`crates/kit` (`button` `dialog` `alert` `field` `tabs` `keys` `tooltip` `copied` `escape`) · needs `theme` `icons` · [cases](port/kit.md) · 1,190 lines

Button, dialog, alert, input, switch, tooltip, key caps, segmented control. **Done.** `./snap kit` draws them all, and `fixtures/buttons.json` holds every colour React's buttons compute to, in every palette.

- **A text field's right-click menu** needs nothing from a part. A Mac and Windows show their own; on Linux `base` draws it over whatever field asked (`field_menu.rs`).
- **A tooltip** is `app.tip(key, trigger, Tip::new("Refresh").keys(hint(app, &[…])))`. `El::help` is for words alone, `truncated` for a name its row may cut.
- **A copy button** holds a `Copied` in its part's state and calls `App::copy(text, mark, tx, at)`.
- **Colour does not inherit** in Rune: a child handed to a `Tip`, an `Alert` or a `Segment` brings its own ink.
- **An alert's buttons** are `Button::cancel` and `Button::action`; a dialog opens on its field, else its first button.
- **A button at work** is `.spinning(busy).disabled(busy)`. `.busy(true)` in place of `disabled` keeps it at full strength.
- **Escape in a field** reaches the window and leaves the focus there, as in a browser. A field that wants it takes it in `on_input_key`.
- **What floats from a dialog**, a tooltip or a menu, is drawn inside its `app.float(…)`, so it lies over it.
- **Hands**: only what React gives `cursor-pointer` shows one. Tabs, segments and icon toggles don't.
- `escape.ts`'s fallback and `focus.ts` are `base`'s, as `Part::key_last` and `Part::focus`. `keyFocus.ts` is Rune's own `hover_group`.

Files: `components/ui/alert-dialog.tsx` `components/ui/alert.tsx` `components/ui/button.tsx` `components/ui/dialog.tsx` `components/ui/input.tsx` `components/ui/kbd.tsx` `components/ui/spinner.tsx` `components/ui/switch.tsx` `components/ui/tooltip.tsx` `components/IconToggle.tsx` `components/Segmented.tsx` `components/TruncatedText.tsx` `components/ShortcutKeys.tsx` `components/TabButton.tsx` `hooks/useCopied.ts` `hooks/useClock.ts` `lib/escape.ts` `lib/focus.ts` `lib/keyFocus.ts` `lib/selectAll.ts`

### kit-lists

`crates/kit` (`menu` `list` `picker` `reorder` `search` `pick` `chip` `rail` `confetti` `bullets` `typing`) · needs `theme` `icons` · [cases](port/kit.md) · 1,713 lines

Menus, the picker list every composer menu and picker is built on, drag to reorder, page search, the settle confetti. **Done**: `./snap kit`.

- A button that opens a menu goes through `menu_trigger`, or `opens_menu` on a task chip. Both open on the way down, as Radix does.
- `Picker` never takes focus: the field above it keeps the caret and moves the pick with `step`.
- `Drags` holds one drag per list. A row that also does something on click gives it to `Drags::clicks`, which a drag swallows.
- `rail_pop` is for a card at the rail's foot, `Place::SidebarFoot`.
- `burst_confetti` takes the button's rect. The window draws the paper, and closes menus when it loses focus.

Left, for their callers: `composer` sends `note_typing` when `Typing` says to and calls `continue_list`; whoever settles a task calls `burst_confetti`.

Files: `components/ui/context-menu.tsx` `components/ui/dropdown-menu.tsx` `components/composer/PickerMenu.tsx` `components/ListGroup.tsx` `components/PageSearch.tsx` `components/PickTarget.tsx` `components/RailPop.tsx` `components/TaskChip.tsx` `hooks/useDebouncedSearch.ts` `hooks/useDragReorder.ts` `lib/list.ts` `lib/typing.ts` `lib/confetti.ts`

### icons

`crates/icons` · needs `theme` · [cases](port/icons.md) · 1,363 lines

Every glyph, file icon and mark. **Done.** `scripts/icons.mjs` generates the drawings from React's own components; the marks take what they stand for and answer a glyph or an `El`: `AgentIcon`, `PrMark`, `kind_glyph`, `machine_mark`, `sandbox_icon`, `tracker_icon`, `file_icon` (`file_pixels` for a chip in the editor), `app_icon`. What a server says of a plugin, a machine or an added agent is the caller's to pass in: a tracker's mark with its plugin's picture is `ui_issues::tracker_icon(app, …)`, a sandbox's `ui_plugins::sandbox_icon(app, …)`. A menu's row that turns its marks with it passes `Ink::lit(rest, lit)` for a colour. `./snap icons` draws them all. Issue status and priority marks are `issue-data`'s.

Files: `components/AgentIcon.tsx` `components/AppIcon.tsx` `components/DrayIcons.tsx` `components/FileIcon.tsx` `components/GitHubIcon.tsx` `components/GitLabIcon.tsx` `components/LinearIcon.tsx` `components/TrackerIcon.tsx` `components/MachineIcon.tsx` `components/MachineMark.tsx` `components/SandboxIcon.tsx` `components/PrStateIcon.tsx` `components/icons/*` `components/settings/ServerIcons.tsx` `lib/fileIcon.ts`

### faces

`crates/faces` · needs `theme` · [cases](port/faces.md) · 1,315 lines

Bot faces, people, the working orb. **Done.** See them with `./snap faces`.

- **A face**: `Face::new(&bot.id, Some(&avatar)).size(…).mood(…).el(look)`. The id sets where in its breath it starts, so prefer it to `bot_face`. Faces of one bot drawn by one line of code, as in a list of its messages or a picker's shapes, want a `.key(…)` each, or they move as one. `.still()` for a face that says who, `.motion(Motion::Subtle)` for the bot's page. `face_of` picks the mood from what a bot is doing.
- **An orb**: `Orb::new(OrbState::Searching).size(…).label(…).el(look)`; `orb` is the working one with no label, for beside words.
- **A task whose subtasks work**: `subtask_spinner`.
- **A person**: `person_photo(look, name, size, url)`, with `avatar_url(email)` for a commit's author. The picture is fetched once it is on screen.
- **The switchers' dots**: `dot_track`.
- **What moves redraws itself alone**: a body breathes in a picture of its own (`grown.rs`), the rest are shapes of a constant number of pieces. Rune then swaps those and leaves the window be; `.live_scale` is for the pointer's touch only.
- They rest while the window is off screen: `hide`, which `base` calls.
- `set_finish` is the dev build's Faces switch; `sidebar-bots` draws the switch and keeps the pick.

Files: `components/BotFace.css` `components/BotFace.tsx` `components/BotAvatar.tsx` `components/Avatar.tsx` `components/SessionAvatar.tsx` `components/Orb.tsx` `components/DotTrack.tsx` `components/SubtaskIcons.tsx` `hooks/useAvatar.ts` `lib/avatar.ts` `lib/botAvatar.ts` `lib/botShapes.ts` `lib/faceFinish.ts` `lib/covered.ts`

### turns

`crates/turns` · needs nothing · [cases](port/transcript.md) · 2,063 lines

The transcript's model, no drawing: turns, folds, joins, what draws a row, queued rows, relays, tool names. **Done.** Ask `app.transcript(id)` for a session's, worked out once for everyone: `turns`, `asks`, `runs()`, `result(call)`, `edits(call)`. Key a memoised row on `item_stamp`. Its media, for the More tab and folds, is `turns::media`; its task list `turns::todos`, drawn by `kit::todo_list`.

Files: `lib/transcript.ts` `lib/turnWindow.ts` `lib/queueRows.ts` `lib/relay.ts` `lib/thin.ts` `lib/todos.ts` `lib/tools.ts`

### text

`crates/text` · needs nothing · [cases](port/markdown.md) · 2,232 lines

Pure rules over text: what in a prompt or reply is a file, a session, an issue, a PR, a link. With their tests. **Done.** A prompt goes through `highlight::highlight_segments`, a parsed reply through `marks::mark`, or its single rules (`file_link`, `code_path`, `web_link`…) where the parser has hooks of its own. Offsets are bytes. What React keeps in a module (known bots, installed trackers, commands) is passed in `Known`.

`borrowed` holds small rules whose files belong to `pictures`, `issue-data`, `mentions`, `prs` and `wire`, since those sit above this crate or stand apart from it: re-export them rather than write them again.

Files: `lib/filePath.ts` `lib/highlight.ts` `lib/markdown.ts` `lib/markdownPlugins.ts` `lib/markdownTable.ts` `lib/mention.ts` `lib/prMention.ts` `lib/sessionTag.ts` `lib/openLink.ts`

### markdown

`crates/markdown` · needs `text` `code` `pictures` · [cases](port/markdown.md) · 2,467 lines

Replies and documents. **Done.** `Markdown::new(key, source)` with `.streaming`, `.paths`, `.session` and `.width`, then `.render(app)`; `markdown_doc` for a document, `file_link` for a path in a row, `link_dialog` for the overlay. It keeps its own drawing: a `memo` round it hides its folds, copies and pictures. `reply` is for a caller with no app: nothing in it folds, copies or opens.

It reads Rune's Markdown parser and builds the same tree of elements React's plugins do, raw HTML included, then draws that itself. `rune-kit-core::markdown` is not used: it has no HTML, no picture inside a link and no cap on a column. Goldens in `fixtures/` come from React's own plugins. Pictures come from `ui-pictures`: `shown` to draw one its own way, `ask` to learn its size while the message is on the page, and `placed` on what draws it to have it read while it is near the window. One in a line of text is read as long as its message is there (`watch`). A message that names a video is drawn afresh each frame, since its player is `media`'s.

*Emphasis* slants, and so does a thought (`note.rs` in `parts/transcript`). Geist has no italic, so Rune leans the upright one. A code theme's italics stay upright.

`pieces` cuts what is very long and has no blank line, so a reply streaming in draws its end anew and not the whole: a paragraph over 5,000 letters where its lines break, a list or a table every 32 rows. Each text has a name of its own, which holds what the reader selected in it as more comes. **A list of messages goes through `copies_whole`**, or what is copied from a cut paragraph has a break in it; such a copy is plain text alone. `long-reply`, in `parts/transcript/examples`, times it. React's own cut (`longReply.ts` and the seven files beside it) is there for WebKit's costs and draws what it did before, so none of it is ported. Left: a giant paragraph in a list or a cell is drawn whole, and a triple click takes one piece. A block of code or a table the reader scrolled keeps its place by its `message` and its number in it (`Reading`), however the message is drawn next: as it lands, under its turn's fold, back from off screen. Code still written follows its newest line, then stands at its top.

Later: `<picture>` ignores `<source srcset>`, so a badge with a dark version shows its light one; hundreds of pictures in a message are checked against each other on every draw; widths and film state are never let go.

Left: `marks.rs` repeats `ui_text::marks`' passes over its own tree, so `marks::mark` there has no caller and one of the two should go; pictures off the web in a line of text are read and held at full size while their message is on the page; a long document come back to is drawn whole at once, to keep its place; a caller can't draw one kind of link itself, which `issue-panel` needs for upload links (`IssuePanel.tsx`'s `components`); formatting left open across blocks is not carried into a raw tag at the message's root.

From `text`: over one run, `find_bare_urls` comes before `find_agent_paths`, as a URL wins a tie. `marks::mark` drops unsafe addresses, not unsafe tags, and its `Element` keeps only `href`, `src` and `alt`: the parser of raw HTML drops the tags and caps the nesting, since a stack overflow ends the app. A table cell is capped at 448px. `open_link::LinkOpen` says "system browser" and which machine printed a link; `Action::OpenUrl` needs both when links are wired.

From `issue-panel`: measured in React, blocks stand 16px apart with nothing above the first (`paragraph_margin(0, 16)`), a list's numbers sit in the text at its left edge in the text's colour, each item is 32.75px, and inline code is padded 6px and 22px tall. Rune reads `\[…\]` as math, which React does not. Any image with `.images()` set is never memoised. None of that is `ui-markdown`'s, which descriptions now use.

Files: `components/chat/Markdown.tsx` `components/chat/MarkdownTable.tsx` `components/chat/LinkDialog.tsx` `components/chat/InlineMark.tsx` `components/chat/FileLink.tsx` `components/MarkdownDoc.tsx` `components/chat/StreamingReply.tsx` `components/chat/LongMarkdown.tsx` `components/chat/LiveCode.tsx` `lib/longReply.ts` `lib/longTree.ts` `lib/lineRuns.ts` `lib/landedReply.ts` `lib/codeTint.ts` `lib/keepBoxes.ts`

### code

`crates/code` · needs `theme` · [cases](port/code.md) · 1,174 lines

Highlighted code and diffs. `diff_view` for a file's diff (`.pane(split)` in the Diff view, `.bare()` in the panel's Changes tab), `code_view` for a ranged read, `file_edits` for a patch, `Fences` and `highlight_fence` for Markdown's code. The caller keeps an `Opened` per diff and hands it each `Press`. Anything memoised round one puts `ui_code::version()` in its version: long code is drawn plain and coloured on a worker. `syntax`, `plain` and `ground` give the code theme's colours to code drawn elsewhere. A diff builds only the rows near the screen, so put it inside a scroll; `cargo run --release -p ui-code --example frames` times it at 6,800 lines. Left: `code_view` still builds every line of its range; `syntax`, `plain` and `ground` follow the palette and not a stored code theme (`ade.codeTheme`); `user.profile.component.html` is Angular here and HTML in React, which reads all after the first dot; `file_edits` keeps no `memo` of its own; `colours.txt` is read on first use, not warmed at idle.

Files: `components/chat/CodeView.tsx` `components/chat/DiffView.tsx` `components/chat/FileEdits.tsx` `components/DiffWorkerPool.tsx` `hooks/useCodeTheme.ts` `hooks/useHighlighter.ts` `lib/codePlugin.ts` `lib/codeTheme.ts` `lib/diff.ts`

### store-index

`crates/store` (`acts` `bots` `crew` `order` `place` `project` `project_acts` `space` `split` `tick`) · needs `wire` · [cases](port/store.md) · 1,129 lines

Sessions, projects, bots, spaces, crews: the lists and their order. Also the index half of `useSessions.ts`: flags, rename, delete, settle, hand over, projects. **Done.**

- Run an action with `app.chats(|store| store.rename(…))`. One that says whether it landed takes a `Then`: `app.chats_then(|store, then| store.set_flags(id, flags, then), |app, went, tx| …)` is told once the hidden tasks under it have moved too, and `nobody()` is for whoever does not ask.
- `Store::projects` and `Store::bots` are worked out from what the servers sent, so write them through `land_projects`, `land_bots` and the actions. A direct write is gone at the next answer.
- `Store::project` is the one project pick, `new-task`'s too. `store.select_project` moves it.
- Drafts are `new-task`'s, in `parts/new-task/src/drafts.rs`. `order::place_drafts` puts them among the sidebar's groups.
- Waiting on others: `notices` plays `tick::wav()`.

Can wait:

- `new-task` has its own `groups.rs` and `paths.rs`, which are `store::project`, `space` and `place`.
- Written more than once: a worktree's removal in `attach-project`; path helpers in `cloud/src/servers.rs`, `text/src/borrowed.rs`, `pulls/src/data.rs` and `settings-spaces/src/space.rs`; filing a project on every machine in `settings-spaces/src/ops.rs`, as `store.set_project_space`.
- The sidebar and `bot-tasks` send their own commands. `store.set_flags` and `store.delete` also reach a task's hidden children, and `store.move_bot` puts a refused move back without a read.
- The sidebar's `scope.rs` and parts of `runs.rs` are `store::project`, `space` and `split`; its bot badge is `store::bots::badge`.

For the shortcuts: `order::units` is the order ⌘⇧↑/↓ walks, one run to a step.

Files: `hooks/useReachableSessions.ts` `lib/projectGroups.ts` `lib/groups.ts` `lib/space.ts` `lib/bots.ts` `lib/crew.ts` `lib/activeSide.ts` `hooks/useActiveSide.ts`

### store-chats

`crates/store` (`chat` `load` `send` `lost` `picks` `seen` `events` `older` `keep` `warm` `cloud`), `crates/base` (`chats` `hover`) · needs `wire` · [cases](port/store.md) · 5,733 lines

Transcripts: load, page, stream, evict, send, queue, fork, reconnect and read marks. **Done** for the server on this machine.

- **Change the store through `App::chats(|store| …)`**, never on `app.store`: it does no I/O, and what a change asks for (an `Effect`) is carried out there.
- `load_older` and `drop_older` page a transcript, `load_older_media` its gallery, `respond_permission`, `answer_questions` and `interrupt` are for cards, `send`, `cancel_queued` and `fork` for the composer, `set_model` and its kin for the pickers, `restore_draft` and `new_bot_chat` for the new task.
- **What is on screen goes to each server** (`set_open_chats`, `apps/desktop/SERVE-PLAN.md`), on every connect and change, so it sends no words of the rest. A server is one `live_state` came from.
- Wrap a session's row in `ui_base::prefetches`, which reads it after a 100ms rest.
- **Another machine's chats are read before the click** (`warm`), 40 at most and 3 at a time over all of them, and held deflated with their tool bodies cut (`keep`, 8 MB between them). Every logged event is taken into its copy too, so a click draws the chat as it is now. Work too slow for the window's thread is an `Effect::Aside`. Rune gives back the memory it used once the window rests, so nothing here trims the heap: that can hold up a frame.
- A new task is `Action::Go(Page::NewTask)`, which clears the last one's error and controls. Go there before `new_bot_chat`, not after.
- Parts hear `Action::GiveBack` and `PromptSent` (composer). What a task says without being asked is `notices`'. `store.error` goes over the composer.
- `note_acp_agents` is fed by each `agent_availability` answer the store reads, so an added agent gets its own stances.
- Also here: `lib/resync.ts`, and what a send needs of `lib/sendLine.ts`, `lib/keep.ts` and `lib/attention.ts`.
- Left, for `new-task`: the repo check before a clone, its failure's notice, and the id a new task's browser was opened under.

Files: `hooks/useSessions.ts` `hooks/useStreamingBlock.ts` `hooks/useChatSession.ts` `hooks/useHoverPrefetch.ts` `hooks/useOlderWrites.ts` `lib/earlyEvents.ts` `lib/provisional.ts` `lib/lostSends.ts` `lib/olderPages.ts` `lib/keptTranscripts.ts` `lib/cloudTranscripts.ts` `hooks/useReadAgain.ts` `lib/notSent.ts` `lib/worktreeClaims.ts`

### machines

`crates/machines` · needs `wire` · [cases](port/wire.md) · 1,002 lines

More than one server at once: remote over SSH, token, relay; offline copies; what waits for a server that is down. The connections are the core's own `servers.rs`, built without `desktop` (#2525). `Net` runs them and plugs into the wire (`Wire::reach`), so every call and event still goes through that one door, and it answers the app commands about servers. What the app keeps about them is one `Machines`, on the app as `app.machines`; in `Part::event`, `app.machines.from()` is the server that sent it. `crates/base/src/machines.rs` merges the servers' lists.

It draws nothing. `cargo run -p ui-machines --example live` prints servers coming and going; `ui_machines::fixture::server` gives a scene one in any state. For the jobs that draw or call it:

- **Flags of a server that is down**: write a session's flags with `app.write_flags(id, flags, …)`, which holds Set aside until the server is back and draws it over the row meanwhile (`crates/base/src/held.rs`). `flags::hold_settle` is for a merged task's settle.
- **cards**, **secrets**: answer through `held::{answer_card, answer_secret_card}`, so an answer waits for a server that is down.
- **docs**: `watch_docs`. **servers**: `links`, `orgs`, `kept::unfinished_warning`.
- **What a server asks of its app** about servers (`Net::asked`): `request` for `dray machine`, `reload_servers`, `island_links`, `start_cloud_machine`, `drop_cloud_machine`, `extend_boat`. `asked.rs` is a copy of the core's `server_list.rs`, to drop once that builds without `desktop`.
- A test or scene answers for the other servers with `app.answer_elsewhere(|server, cmd, args| …)`.

Files: `lib/servers.ts` `lib/serverCache.ts` `lib/heldAnswers.ts` `lib/heldFlags.ts` `lib/serverOrgs.ts` `hooks/useServerOrgs.ts` `hooks/useOrgLink.ts`

### editor

`crates/editor` · needs `text` `icons` `kit-controls` · [cases](port/composer.md) · 1,301 lines

The rich text field: chips, paste, undo, IME, history. React fights `contenteditable`; Rune has `TextEdit` with inline boxes. The composer and the reply box sit on it. An issue's comment box does not: React's is a plain `<textarea>`.

**Built.** An `Editor` holds the draft (a string and a byte caret); `Field` draws it. Give it a `Parse`: `ui_text::highlight` with the issue titles put in. The owner brings the rest: `on_key` for Return, Escape and the menus, `on_paste` to ask the clipboard for files, `take_key` for typing that starts elsewhere, `window_focused` when the window comes and goes, `reveal` after putting a draft in, and `measure` to choose between one line and two rows (not while something is being composed). One `Editor` per session, each drawn under a key of its own (`editor/<session>`): two under one key would share a focus and neither would hear it move.

Left, both small: a right-click or a middle-click past a tag left open puts the caret by the old layout, since Rune focuses the field without `on_input_press` (wait a frame before opening the tag); and Escape scrolls a long draft back to its caret.

Files: `components/composer/RichInput.tsx` `lib/richDom.ts` `lib/richText.ts` `lib/chipCopy.ts` `lib/composerFocus.ts`

### pictures

`crates/pictures` · needs `wire` `kit-controls` · [cases](port/media.md) · 2,092 lines

Loading, caching and sizing pictures from any server, and the rows that show them. **Done.** Rows: `image_row`, `media_row`, `gallery`, `proof_image`. A small list's thumbnail is `small_thumb`; any other picture is `Picture::file` or `Picture::url`. A caller that draws one its own way reads `shown` and keeps it read with `placed`, which is told the `Room` it is drawn in, or with `watch` where it has no place to go by. **One is decoded at one and a half times the pixels it is drawn at**, the viewer's too: with no more than that it goes soft wherever it does not start at a whole pixel; `Drawn::size` is its own size, not `image`'s. Its pixels are the graphics card's alone, which lets go of them while the window is hidden, so draw `Drawn::layers()`: a 200 px copy stands in till they are back. **Those in view are held whole meanwhile**, 64 MB of them at most, so the window comes back sharp. `Rested` is what stands in for a video with no player: a JPEG of its last frame at the size it is drawn, and 200 px of it decoded. A row in a chat gives them `Root::chat(session)`, or every picture counts as on screen, and puts `version(app)` in its `memo` version. **Where one is comes from `on_placed`, never `on_layout`**: that leaves out `El::offset`, which moves the window over a running turn by the height of all the work above it, so its pictures read as far below the view and stayed grey. See them with `./snap pictures`. **A path on another machine must be qualified** (`Picture::on`, `place::qualify`) before it gets here, or it is looked for on this one and drawn as an empty tile. A picture Dray keeps there comes over `/file`, any other through `read_file`, 5MB at most. A video is `clip`: on macOS and Windows its bytes, read a span at a time as the player asks; on Linux its address and token, since Rune breaks bytes handed to GStreamer. WebM and Matroska open on no Mac, their Vorbis or Opus sound alone excepted (Rune's `ogg-audio`, which decodes it with what onboarding's music already ships). **`Player` is the system's own or, for what that can't play on a Mac, Dray's** (`another`, [`crates/decoder`](crates/decoder/README.md)): never name `rune::Player` for a reader's file.

For later: a web picture the viewer names should be its `alt`; refusals are written to disk one by one; what `carry` keeps never expires.

The texture budget is set here, for the whole app, from what is drawn: Rune's own 48MB is two Retina screenshots.

Files: `components/chat/ImageGallery.tsx` `components/chat/ImageRow.tsx` `components/chat/MediaRow.tsx` `components/chat/ProofImage.tsx` `hooks/usePictureView.ts` `hooks/useFirstFrame.ts` `lib/imageCache.ts` `lib/mediaPath.ts` `lib/pictureRoot.ts` `lib/pictureSize.ts` `lib/thumbnail.ts` `lib/firstFrame.ts`

### prs

`crates/prs` · needs `wire` `store-index` `store-chats` · [cases](port/pulls.md) · 2,130 lines

Pull request data: marks, status, checks, readiness, polling, and the merge button with its counts. Six screens draw it. **Done.** The part is `ui_prs::PrData`, asked through functions in `ui_prs`: `watch` says which checkouts are on screen, `watch_as` the same for one of several screens, `pr_for` answers a row's mark, `show_prs` and `prs` run a panel, `merge_button` and `merge_control` draw the two buttons. `draw` only reads; every ask goes out from a handler. `sidebar` says the repos of the tasks it lists; the pull requests page's own join once `pulls` asks `ui_prs`.

Files: `components/changes/Counts.tsx` `hooks/usePrDetail.ts` `hooks/usePrMarks.ts` `hooks/usePullRequest.ts` `lib/pr.ts` `lib/prSync.ts` `lib/mergeAccess.ts` `lib/repoAccess.ts`

### issue-data

`crates/issues` · needs `wire` · [cases](port/issues.md) · 2,881 lines

Issue data: trackers, tags, search, states, colours. Five screens draw it. **Done.** `ui_issues::data(app)` is what a view reads; the functions beside it change it from a handler and ask the server. Say what is on screen with `show_page`, `show_task_issues` and `search`, again whenever that moves, and the reads follow. `status_menu`, `priority_menu`, `label_chip` and `state_icon` draw. Tag offsets are bytes, not UTF-16.

Every answer of who is signed in to what is told with `Action::TrackersRead`, for a part that holds something by it. Whoever adds or removes a plugin calls `ui_issues::trackers_moved`.

Files: `components/IssueLabelChip.tsx` `components/IssueMenus.tsx` `components/IssueStateIcon.tsx` `hooks/useIssues.ts` `hooks/useIssueSearch.ts` `hooks/useIntegrations.ts` `lib/issue.ts` `lib/issueColor.ts` `lib/issuePages.ts` `lib/issueServer.ts` `lib/issueTracker.ts` `lib/refusedTrackers.ts` `lib/trackerPlugins.ts`

### settings-rows

`crates/settings-rows` · needs `kit-controls` · [cases](port/settings.md) · 643 lines

The rows, cards and confirms every Settings tab is made of, the tab list, the org badge, copy prompts, and what a tab shows in place of a list (`empty_row`, `signed_out`, `unread`). **Done.** A tab puts a control beside the page's title with `header_action` (`header_lead` ahead of it), and `settings` draws the tab inside `with_heading` to collect it. A list that drags is `RowReorder`; move its `Writing` into the write's reply. One stand-in to swap out: `slide.rs` for `kit-lists`' drag to reorder. See it with `./snap settings-rows`.

Files: `components/settings/SettingRow.tsx` `components/settings/SettingsCard.tsx` `components/settings/InRowConfirm.tsx` `components/settings/headerAction.tsx` `components/settings/rowReorder.tsx` `components/settings/CommandChip.tsx` `components/settings/OrgBadge.tsx` `lib/settingsTabs.ts` `lib/copyPrompts.ts`

### signin

`crates/signin` · needs `kit-controls` `wire` `term` · [cases](port/accounts.md) · 789 lines

Signing an agent in: the dialog, the method picker, the account list behind it. Five screens open it. **Done.** A screen calls `dialog::open` from a handler and `dialog::float` while drawing. It runs on whichever machine it is opened for, through `Machines`, whose default is the app's own list; a test puts its own there. `ServerUpdateLine.tsx`'s lines are here too (`failure`), since a part can't draw another's.

A device login whose wait ends gets a fresh code by itself, up to five times (`agent_login_again`). A screen that reports failures opens it with `dialog::open_telling`.

React opens the dialog from `bots`, `cloud-bots`, `composer` (GitHub), `composer-notices` and `onboarding`. Left: number each opening, so after `forget` and `open` on one id a late reply can't reach the new dialog. `cloud` (#2539) has its own `SignInAgent`, login and server update; the second to merge should use the first's.

Files: `components/AgentSignIn.tsx` `components/settings/SignInMethod.tsx` `components/ServerUpdateLine.tsx` `hooks/useAgentAccounts.ts`

### vault

`crates/vault` · needs `kit-controls` `wire` · [cases](port/secrets.md) · 588 lines

The vault's state on each server and its unlock form. **Done.** `Vaults` is a part that listens; `unlock_card` and `unlock_form` are drawn by whoever holds the place (`secrets`, `bot-tasks`, `servers`).

**A form that takes a secret** wraps each such field in `secret_field(key, …)` and itself in `secret_form(app, …, &keys)`, holds a try with the kit's `busy` in place of `disabled`, and calls `keep_caret` as it sends. The caret then stays through a wrong try and a press on the card, and what is typed as the card closes goes nowhere (`src/keys.rs`). A cover's `key_first` must ask `ends_with_field` first, since the window gives its keys to the top cover alone.

Files: `components/chat/VaultUnlock.tsx` `lib/serverSecrets.ts` `lib/serverVault.ts` `lib/vaultWait.ts` `lib/secretKeys.ts`

### cloud

`crates/cloud` · needs `wire` · [cases](port/sandboxes.md) · 1,876 lines

Which machine a task runs on: Dray Cloud, Boat and the other providers. Data only. **Done**, as `app.cloud`: a view reads it, a handler asks it, `app.wait(…)` hands back what a call answers.

From `vault`: `seal_from` should wake a stopped sandbox first. The secret cards, its one caller, wake it themselves (`parts/secrets/src/machines.rs`).

Files: `lib/boat.ts` `lib/byoBoat.ts` `lib/cloud.ts` `lib/cloudAccount.ts` `lib/cloudApi.ts` `lib/cloudBots.ts` `lib/boatWarm.ts` `lib/serverUpdate.ts`

### open-with

`crates/open-with` · needs `kit-controls` `icons` · [cases](port/files.md) · 498 lines

The Open in button and the list of apps behind it. The app detection is Rust in `src-tauri`, app-only.

**Done.** `open_in_button(app, id, path, &DIR_OPENER, line)` draws it, with `FILE_OPENER` and `TERMINAL_OPENER` beside it; `open_file` is what a file link calls. Detection and launching are `dray_core::apps`, run in this process on a thread of the crate's own. In a snapshot, `app.answers` answers `list_open_apps` and `open_in_app` instead.

Files: `components/OpenInButton.tsx` `hooks/useOpenApps.ts` `lib/openWith.ts`

### term

`crates/term` · needs `theme` · [cases](port/terminal.md) · 164 lines

The terminal itself, as xterm.js draws and types it. **Done.** `Engine` is one terminal: `write` its output, `fit` and `view` it, give it `key`s, and hear what is typed and which links are pressed through `Said`. `app/src/emulator.rs` hands it to `terminal`, whose pane holds it. Emulation is OpenCode's `terminal` crate (libghostty-vt); see *Libraries* for its build. Left: questions in a replayed scrollback are answered into the live shell, as React's are, and Ghostty answers more of them (mark the first write after `reset` a replay and drop its replies); it answers `CSI ? u` though keys are never sent the kitty way; a theme report (mode 2031) waits for the next output; `parts/terminal`'s own `ansi`, `selection` and `cursor` colours are unused, `theme.rs` holding them; Ghostty's notice, and what it links in; not tried on a Mac, Windows or a real input method. `App.listener` is the window's one modifiers hook: extend `hearing()`, never add a second.

Files: `lib/terminalEngine.ts`

### pages

`crates/pages` · needs nothing · [cases](port/browser.md) · 30 lines

The browser engine. **Done.** `Pages` wires OpenCode's `browser-pane` to their engine with [our changes](crates/pages/engine/README.md): profiles that last, a page at a set size, DevTools, pop-ups that keep their opener. `engine/build.sh` makes it for each system, signed on a Mac, and `index.sh` the one index. A build has no browser unless it names an index. `cargo run -p ui-pages --example page` opens one. Notes: [browser-engine](port/browser-engine.md).

What a page says of itself (`Page` and `Runtime` events) comes out of `Pages::poll` as `Event::Said`. `quit` ends the engine with the app.

On a Mac the engine's own windows (DevTools, print, the pickers) get their clicks and keys from the engine's `mac_windows.rs`. An engine whose app is gone ends itself after 25 seconds, whatever it still shows.

An edit's chord goes to the page as a key that carries the edit (`keys::edit_press`), so the page hears it and may refuse it. On Wayland the client keeps ⌘C, ⌘X and ⌘V for itself, and a page never hears those three.

Left: the Windows engine was never run.

Files: `lib/chromium.ts`

### desktop

`parts/desktop` · needs `base` `wire` · [cases](port/desktop.md) · 234 lines

What only the OS does: the native menu, single instance, deep links, dock badge, banners, idle, window place, quitting, telling the server which chat is on screen. **Works.** The notes list all 111 app-only commands with their owners. It hears the window through `Part::window` and answers its commands through `Part::answer`; copy that for yours.

It only stops the server, for *Quit and stop sessions*; `packaging` starts it. The server's calls back into the app (`show_session`, `selected_session`) are `App::asked`'s. A window place carried over from today's Mac app is read at the scale of the display it was on; that wants a look on a Mac with two.

On Wayland nothing tells the app of input in other apps: X's idle clock is off there. So the reader counts as at the computer, for phone alerts, only from what this window hears (`viewing.rs`). What an input method composes is not heard yet, only its keys that reach the window. `ext-idle-notify` and GNOME's idle monitor would say the rest.

To settle before Rune ships: a `dray-serve` built by `release-cli.yml` has no analytics key, so what `telemetry` sends through one is lost. The app's own server has it.

Files: `hooks/useDockBadge.ts` `lib/attention.ts` `lib/presence.ts`

## Wave 2: the screens

Each needs only wave 1. Where a needed crate is still thin, use what is there and list the gap in your PR.

### shell

`parts/shell` · needs `kit-controls` · [cases](port/shell.md) · 1,023 lines

The window's frame. **Done.** What other jobs hang on it:

- The frame is `ui_kit::frame` and draggable widths are `ui_base::resize`, for Settings, splits and Files to draw with too.
- **The main column keeps the views a task has been on, hidden** (`main_column`), so each has its scroll place on the way back. They go when another task opens. A kept view is drawn while it is off screen and its `on_unmount` never fires, so ask `app.nav` before acting on a key or a timer. Terminal and Files are left out (`keeps`), since they start and stop their work on mounting, and so are the pages: Issues puts its own scroll back.
- **What `Place::AboveComposer` answers lies straight in the main column**, over the composer's row, as in React. A task's card takes at most 70% of the column and scrolls past that: in a wrapper of its own it lifted the composer over its buttons (#2780). One taller than its room opens on its question. `app/src/foot.rs` holds every card to it.
- The new task has a view of its own, `app.new_task_view()`: a terminal lit in its row, or the browser. `Action::Show` sets it while the new task is up, and a task's view otherwise.
- `app.nav.main()` is the page the frame shows, under New bot and Settings. Ask it, not `nav.page`, for what is on screen.
- **`Place::Backdrop` is every part's, the first in `PARTS` lowest**: the voice's glow, then the holiday scene.
- On glass the frame's own pieces wear `Theme::frame_scrim`. `DRAY_UI_GLASS=1 ./snap <part>` draws a Mac's window.
- `Place::PagePanel` is a page's panel, a sheet of its own beside the page's, and `None` with nothing picked.
- The branch button knows git's own reading of the branch only from the pull request on it (`branch.rs`); a checkout moved by hand shows the recorded name until `pr-panel` shares its `head`.

Files: `components/layout/AppShell.tsx` `components/layout/WindowControls.tsx` `components/layout/BranchButton.tsx` `components/ResizeHandle.tsx` `hooks/useFullscreen.ts` `lib/resize.ts`

### sidebar-list

`parts/sidebar` (`list` `row` `menu`) · needs `store-index` `faces` `prs` · [cases](port/sidebar.md) · 3,817 lines

The task list: rows, stages, rails, menus, search, settled, drafts, jump badges. **Done.**

Files: `components/Sidebar.tsx` `components/LineageRails.tsx`

### sidebar-bots

`parts/sidebar` (`bots` `filter` `hover` `scope` `spaces` `rail` `swipe` `dots`) · needs `store-index` `faces` · [cases](port/sidebar.md) · 54 lines

Bot rows, the project filter, the space switcher, the 56px rail, swiping through the filter. Also from `Sidebar.tsx`. **Done**, bar what others hold:

- `store-index`: `Action::Tick`, the filter's sound, plays nothing.
- `faces`: `dots.rs` is a stand-in for `DotTrack`.
- Anything that opens a task from outside the sidebar sends `Action::Follow` first, so the filter and space come along.
- What a space shows is `scope.rs`'s to say: a bot's tasks go with the bot, and only the rest by their project (`store.homes`). `runs::keep_in_space` puts away an open chat or bot the space hides.
- A card that sits on the rail draws at `Place::RailFoot`.
- The bot dialogs take `Action::EditBot` and `DeleteBot`; the new task page reads `nav.new_bot`.

Files: `lib/swipe.ts`

### transcript

`parts/transcript` (`lib`) · needs `turns` `markdown` · [cases](port/transcript.md) · 1,653 lines

The scroller: following the end, jump to it, spots kept per chat, older pages, the skeleton. **Done**, but for what waits on other jobs:

- `machines`: the skeleton breathes while a remote server is connecting. It stands still till the store says which are.

`jump` goes to the message a quote answers and lights it, reading back to one above what is held. "Waiting on you" is drawn over a task's open cards.

Files: `components/Chat.tsx` `components/chat/TranscriptSkeleton.tsx` `components/chat/KeepSelection.tsx` `components/chat/KeepPlace.tsx` `lib/keepSelection.ts` `lib/heldPlace.ts`

### turn-rows

`parts/transcript` (`rows` `live` `note` `said`) · needs `turns` `markdown` `code` · [cases](port/transcript.md) · 2,107 lines

One turn: prompt, reply, thinking, the live window with its 300ms slide, footers, queued prompts, the indicators. **Done.** Secret lines draw their own (`secrets`). `body.rs` colours what a prompt names and says what each opens; a bot's tag is pressed in a bot's own chat alone.

A reply the reader selected in while it was written, or is scrolled up in, stays a row of its own, under the name it had, until the event after they let go of it (`ui_talk::Landing`, a bot's chat too): Rune drops a selection whose texts are renamed, and a list's place with the row it stood at. One in a message already in the live window still goes as the turn ends.

**Nothing moves under the reader as a turn's work goes on or folds** (React's `heldPlace.ts`). The list keeps the row at the top of the view by itself. A running turn's window is one row to it, so `State::stay` (`live.rs`) puts back the first of its rows still drawn as the window moves on, and `stay` in `lib.rs` as it folds: where all that was on screen went, what follows comes a third of the way down. The fold's line over that window is no place of the reader's, so with it at the top the same holds. A reply landing at the end is drawn as high as it is, then in a window of that height, and only then slides (`Landing`), so its last words are never cut off. Rune lays out a row where it is without its `offset`, which both count in. A scroll still under way goes on: rows that stay in the window are held with `keep_on_screen`, which a wheel's easing survives, and work that folds is drawn as it was till the scroll comes to rest (`come_to_rest`, 80ms after the wheel last turned or the chat last moved), since Rune ends one to put a row that is drawn elsewhere. Only where the one row filling the view leaves the window does it stop, as the view then jumps to what follows. A jump to a message is left alone.

**What a press opens, opens under the line pressed**, a bot's chat too. A chat at its end, or that fits its pane, follows it, and would take the height that comes for something new: both Rune (`stick_bottom`) and `Scroll::heard` go to the end by themselves. So a press that opens or shuts something a chat may hold calls `ui_base::opens(app, tx)`, and so does a reply that brings what was opened. The chat follows again with the next event it hears, if the reader is still at its end.

A message is replied to from beside it or with a swipe, and a prompt that answers one carries its quote, all `ui-talk`'s. Reactions are a bot's chat's alone.

Files: `components/chat/TurnBlock.tsx` `components/chat/EventRow.tsx` `components/chat/UserMessage.tsx` `components/chat/AssistantMessage.tsx` `components/chat/Reasoning.tsx` `components/chat/ClampedBody.tsx` `components/chat/ApiRetryIndicator.tsx` `components/chat/WorkingIndicator.tsx` `components/chat/BackgroundTasksIndicator.tsx` `components/chat/QueuedMessages.tsx` `lib/pluginBrand.ts`

### tools

`parts/tools` · needs `turns` `code` · [cases](port/tools.md) · 1,044 lines

Tool calls: one row each, grouped runs, what each expands to, the call still being written. **Done.**

Files: `components/chat/ToolCall.tsx` `components/chat/ToolGroupRow.tsx` `components/chat/StreamingToolCall.tsx` `components/chat/SubagentRow.tsx` `lib/streaming.ts`

### cards

`parts/cards` · needs `kit-controls` `store-chats` · [cases](port/cards.md) · 1,104 lines

Permission and question cards that answer, drawn at `Place::Ask` for a chat's own, which takes keys only in the focused pane, and at `Place::AskBeside` for a subtask's over its parent's composer: cut shorter, taking no caret, second to the keys. `Place::PostAsk` and `Place::PostAnswers` draw one in the Feed. The question's rows are the Feed's design, not React's: where one answer is asked for, a press or its number sends it. The open questions of every session are `app.store.questions` with `card_questions` and `app.dismiss_question`, and their face is `question_glyph` in the kit; `bot-waiting` draws the "Waiting on you" card from them.

Files: `components/chat/PermissionRequest.tsx` `components/chat/QuestionRequest.tsx` `components/chat/QuestionGlyph.tsx` `components/ui/questionnaire.tsx` `lib/cardKeys.ts` `lib/questionDrafts.ts` `lib/questions.ts`

### feed

`parts/feed` · needs `cards` `prs` `markdown` `editor` · [cases](port/feed.md) · 0 lines

The Feed, what waits on the reader and what has finished, newest first. **An experiment, off until Settings › Labs turns it on** (`App::feed_on`, `crates/base/src/feed.rs`). On, it is the page the app opens on. Off, there is no row, page or ⌘J, and this part does nothing but draw its picture there: check `feed_on` before adding work to it. It is not in the React app: its spec is [frames/feed/SPEC.md](../desktop/frames/feed/SPEC.md), drawn by the frames ending in `-4`.

- **What makes a post is `posts.rs` alone**, one function with its own tests. `heard` reads the last words of each unread chat, `gather` puts them with the open cards and questions, and `items` keeps each post with what the reader did to it. Nothing is stored: a restart works it all out again.
- **The cards are `cards`' own**, at `Place::PostAsk` and `Place::PostAnswers`, and say `Action::Answered` once pressed or turned down.
- **A post in reach keeps its place.** One the pointer is on or the reader writes in stays where it is on screen as others come in above it (`items::merge`), and nothing above the caret leaves. One with its reply box open never does. Holding one from the top of the list needs room under it (`pushed`), given back as posts leave.
- **Its picture in Labs is `sample`**: two made-up posts through `view::post`, at `Place::FeedSample`, which Labs shrinks and crops. It takes no press, and draws with the Feed off.
- `FeedFacts` tells the sidebar how many wait, and dictation which box is open.
- **What it counts** goes out as one `feed_daily` a day (`docs/analytics.md`): `Report::Feed` with a closed word, once the server has taken the press. `items::show` counts a post in view, `items::elsewhere` one dealt with anywhere else.
- Faces are still, so a page of posts at rest draws nothing.
- It needs `inView` on `questions_changed`, and `questionsInView` in `live_state`, to know a question is still in its chat's latest message. From an older server that post is an unread one until it is read, and comes back once the question reaches the card.

### composer

`parts/composer` · needs `editor` `store-chats` · [cases](port/composer.md) · 2,288 lines

The composer: the box, its toolbar, send, stop, drafts, the context ring. **Done**: `./snap composer`. A prompt goes through `app.chats(|s| s.send(Prompt { … }))`, the one way to send. The store hands a failed or taken-back one over in `Action::GiveBack`, and says it went in `Action::PromptSent`; a new task's carry the `prompt.id` that `Action::Sending` named, in place of the old `SendEnded`. What a send needs of another machine first comes as `Action::Errand` (`errands.rs`): one made, one that reaches the repo, one woken, its files.

Its neighbours draw into it: `Place::ComposerModel`, `ComposerTools`, `ComposerStance`, `AgentUpdate`, `Attachments`, `ComposerSend`, `ComposerGlow`, `ComposerMenu`, `Handoff`, `Replying`, `TaskStatus`, `AboveComposer`. A part takes a key ahead of the box with `Part::typing_key`, and stops a send with `blocks_send` or, with a reason to show, `holds_send`.

Left:

- Making, waking and cloning are only unit-tested: nobody has run them on a real sandbox. An ACP agent isn't carried onto a machine just made (`carryAgent`).

Files: `components/ChatInput.tsx` `components/composer/SendButton.tsx` `components/composer/ComposerToolbar.tsx` `components/composer/AttachLine.tsx` `components/composer/ContextMeter.tsx` `components/composer/TaskStatus.tsx` `hooks/useDraft.ts` `hooks/useComposerPrefs.ts` `lib/sendLine.ts` `lib/promptSuggestions.ts`

### attachments

`parts/attachments` · needs `pictures` `editor` · [cases](port/composer.md) · 657 lines

Attaching by picker, paste and drop, the tray, uploads to another machine. The composer draws `Place::Attachments` over its text and `Place::DropToAttach` over its card. What it and the transcript call (pick, paste, upload, wait, sent files) is `crates/attachments`.

Files: `components/composer/AttachmentTray.tsx` `hooks/useAttachments.ts` `hooks/useSentFiles.ts` `lib/sentFiles.ts` `lib/attachPick.ts` `lib/filePicker.ts` `lib/uploads.ts`

### pickers

`parts/pickers` · needs `kit-lists` · [cases](port/pickers.md) · 2,428 lines

Model, effort, fast, agent and stance, and the agents' own updates. **Done**: `./snap pickers`, 17 scenes.

It answers `Place::ComposerModel`, `ComposerStance` and `AgentUpdate` for the composer, `ModelPicker` for New bot (the same pick, drawn again, with the server whose agents it offers and those to mark as signed out), and `StartModel` for a box that starts tasks on a pick of its own, which hears `Action::PickStartModel`. A change to the composer's own acts `Picked`; a new agent is first offered as `PickAgent`, which New bot takes to sign it in; the agent chord goes past one that is taken. `PickModel` is the same for a model. A send waits through `holds_send` while the picked agent's files are written over.

What other parts share: `ui_base::agents` (which agents are on, their names, marks and effort words, the auto-update switch), `ui_base::shortlist` (the starred models), the store's `stances`, `stance_for`, `pick_on` and `takes_images`, and `app.cloud.carry_agent`, which takes an added agent to a task's own machine.

⇧Tab is heard ahead of what has focus, or Rune would step back a control. An open menu over the composer gets it first, and a terminal keeps its own.

Left: `sandboxes` still has its own `carry`, which `carry_agent` can replace.

Files: `components/composer/ModelSelector.tsx` `components/composer/ModelLibraryDialog.tsx` `components/composer/PermissionSelector.tsx` `components/composer/AgentUpdateLine.tsx` `hooks/useAgentAvailability.ts` `hooks/useAgentUpdates.ts` `hooks/useEnabledAgents.ts` `lib/acpAgents.ts` `lib/agentUpdates.ts` `lib/fastMode.ts` `lib/liveControls.ts` `lib/model.ts` `lib/permission.ts` `lib/starredModels.ts`

### mentions

`parts/mentions` · needs `kit-lists` `editor` `text` `issue-data` `prs` · [cases](port/mentions.md) · 998 lines

The composer's `/` `@` `#` `&` menus. **Done**, on stand-ins for what is not in yet: each file in `parts/mentions/src/owed/` names the crate that replaces it, with its tests to move along. `lib/slash.ts` is `ui_text::slash`.

A composer has five things to do for them, and `parts/mentions/fixtures/composer.rs` does them all: send `Action::Typed` when its text, caret or session changes and when it comes on screen; offer each key to `app.typing_key` before its editor, never while an IME composes; take `Action::Compose`, keeping the focus; send `Action::Sent` before it clears; draw `Place::ComposerMenu` after its card, in an element the card's own size.

Files: `components/composer/BotMentionMenu.tsx` `components/composer/FileMentionMenu.tsx` `components/composer/IssueMentionMenu.tsx` `components/composer/SessionMentionMenu.tsx` `components/composer/SlashCommandMenu.tsx` `components/composer/MentionRepoPicker.tsx` `components/IssueTrackerChips.tsx` `hooks/useBotMentionRepo.ts` `hooks/useFileSearch.ts` `hooks/useSlashCommands.ts` `hooks/useRecentCommands.ts` `lib/slash.ts`

### new-task

`parts/new-task` · needs `composer` `pickers` · [cases](port/new-task.md) · 1,265 lines

The page a task starts on, its project, branch, worktree and machine pickers, prewarming. **Done**: `./snap new-task`. Other parts read `ui_base::Start` and speak to it through `Action`. Machines and sandboxes come from `app.cloud`, the agent's picks from the store's `controls`. It draws the machine picker for the Pulls and Issues start boxes too, `Place::StartMachine`. Left: asking a machine whether it can clone the repo as the menu opens, rather than once it is up; removing the picked project lands on the space's first, where React takes the last selected; warming a worktree asks no server version, which matters with `machines`; any `Typed` with new text warms, where React warms on what the reader typed alone, not a restored draft.

Files: `components/composer/ProjectSelector.tsx` `components/composer/BranchSelector.tsx` `components/composer/WorktreeBranchSelector.tsx` `components/composer/WorktreeToggle.tsx` `components/composer/MachineSelector.tsx` `lib/prewarm.ts` `lib/worktreeBranches.ts` `lib/scratch.ts` `hooks/useDrafts.ts`

### attach-project

`parts/attach-project` · needs `kit-controls` · [cases](port/new-task.md) · 712 lines

Attaching or cloning a project, switching branch, removing a worktree. **Done.** Another part asks through an `Action`: `AttachProject(server)`, `AskSwitch { branch, dirty, over }`, `DeleteWorktree { session, ask, quiet }`. The answers come back as `PickProject(path)` and `SwitchBranch { branch, stash }`, which `new-task` takes. The popover is up while `app.menu("branch-switch")` is. Costs and the failure's words are `ui_store::worktree`. Every deletion is `Store::remove_worktree`, and a refusal is a card. Left, waiting on `open-with`: the terminal button beside `gh`'s command.

Also left: the popover closes as a button is pressed, where React keeps it up and the branch picker held until `checkout_branch` answers, so `new-task` holds the picker for the checkout itself. A disabled field only fades, where React fills it too.

Files: `components/composer/AttachProjectDialog.tsx` `components/composer/BranchSwitchDialog.tsx` `components/WorktreeDialog.tsx` `lib/worktree.ts`

### notices

`parts/notices` · needs `kit-controls` `prs` · [cases](port/notices.md) · 1,049 lines

The notice stack, when a desktop banner goes up and what its click opens, PR-ready cards, sounds, settling with its worktree offer, Boat warnings (off, as in React). **Done.** `desktop` posts the banners.

Other jobs ask through `Action`: `Raise`, `Retire`, `Play`, `Banner` and `Settle`. A change of `ade.space` is noticed on its own. `Action::Notice` is no card: it is the error line over the composer.

From main (#2512): a card acted on carries `done` itself, and a `worktree-failed` card takes the place of the one saying "Deleted". The words are `ui_store::worktree::worktree_notice`.

Files: `components/NoticeStack.tsx` `components/BoatWarnings.tsx` `hooks/useNotices.ts` `hooks/usePrReady.ts` `lib/notify.ts` `lib/sound.ts`

### composer-notices

`parts/composer-notices` · needs `signin` `cloud` · [cases](port/notices.md) · 591 lines

What sits above the composer when it can't send: offline, logged out, agent missing, sandbox asleep. **Done.** `choose.rs` holds App.tsx's order. `Reach` reads the server a task is on from `app.machines`; `Away` is what `new-task` and `cloud` have to fill, so the cloud steps draw only in snapshots. Left for others:

- `faces`: the orb's motion. `signin`: the in-app login.
- `pickers`: setting `Store.picked`, and looking again for a missing agent when the window comes back (`recheck_agent`), without which "isn't installed" stays up after an install until a reconnect.
- `composer`: taking `Action::Submit`, honouring `App::send_blocked`.
- `cloud`: "Set up" opens the Cloud tab but not on its project, which wants the org beside `Away.unbuilt`.
- `new-task`: drawing `Place::AboveComposer(None)`.

Files: `components/composer/AcpSignInNotice.tsx` `components/composer/AgentMissingNotice.tsx` `components/composer/AutoContinueNotice.tsx` `components/composer/BoatNotice.tsx` `components/composer/CloudNotice.tsx` `components/composer/LoginExpiredNotice.tsx` `components/composer/ServerOfflineNotice.tsx` `lib/auth.ts`

### tabs

`parts/tabs` · needs `kit-controls` `icons` · [cases](port/tabs.md) · 1,997 lines

The titlebar row: a task's views, subagent and bot-task tabs, breadcrumbs, ⌘W. **Done**, bar what others bring:

- `browser` answers `Part::tabs` and `Part::tab` ([tab.rs](crates/base/src/tab.rs)) with its pages. Order, closing, ⌘⇧T, renames, drags and menus are already here, and files, terminals and subagents are read off `store.files`, `store.terminals` and `app.runs`. `splits` adds group tabs.
- A bot row's Files or Diff tab draws `View::Files` or `View::Changes` on the key `pick:<tab>:<session>`, and answers `Place::PickHead` for the head of its list. `files` draws it; `changes` has to.
- It keeps `nav.row` for `right-panel`, which hides the panel for a wide view (`lib/sidebarAuto.ts`).
- The machines + ▸ Terminal lists are `app.cloud`'s.

Files: `components/layout/ViewTabs.tsx` `lib/taskTabs.ts` `lib/tabOrder.ts`

### media

`parts/media` · needs `pictures` · [cases](port/media.md) · 498 lines

The full-screen picture viewer and the video player. **Done.** Others reach it by `Place::Player`, `Place::Thumb` and `Action::ViewMedia`; a message's pictures and recordings go in one list. A composer's tray sends `Action::OpenPictures`, and a list that keeps its own place draws `Place::Viewer` and takes `Action::Viewer`. H.264 and VP9 both play on Linux, through GStreamer. **A file the system's player shows nothing of gets another** (`ui_pictures::another`, from `clips::look_on` here and `check` in `files`' viewer). One with no picture plays as sound: a Mac's and Windows' video player fail it, so it takes a sound player, under the same controls at the size of a video not yet known. All else is for Dray's own decoder, on a Mac alone. One with a picture that nothing here can play is not played as sound, since that would pass for all of it: the viewer says so (`Clips::refusal`), and a chat draws nothing; Linux plays what it has decoders for, so there an AV1 file can be sound alone. Its pictures and clips are `ui-pictures`', so one the chat drew is up at once. **Only a recording on screen, or half a window from it, has a player** (`clips::settle`), or one that plays: the rest are stills, and leaving the chat drops those too. A frame that only the graphics card holds makes no still on Linux, so there the four drawn last keep their players. One flicked past before its first frame still gets its still, six at a time: on Linux a player brings no frame unless something asks for it, so `ui_pictures::bring` does.

Files: `components/chat/ImageLightbox.tsx` `components/chat/ProofVideo.tsx` `components/chat/VideoPlayer.tsx`

### secrets

`parts/secrets` · needs `vault` `signin` · [cases](port/secrets.md) · 2,050 lines

Secret request and sign-in cards.

**Done**, the Unlock vault card with them. A card is any `Place::Ask` or `Place::AskBeside` that names a secret; the lines are `Place::Row`. A decline given while its server is down closes the card and goes once it is back.

Files: `components/chat/SecretRequest.tsx` `components/chat/SecretPicker.tsx` `components/chat/SignInRequest.tsx` `components/chat/VaultMachinePicker.tsx` `components/chat/VaultMenu.tsx` `hooks/useSecretParties.ts` `lib/secretPicker.ts` `lib/vaultChoices.ts`

### right-panel

`parts/right-panel` · needs `kit-controls` `markdown` `pictures` · [cases](port/right-panel.md) · 1,298 lines

The panel's frame and tabs, the plan, attachments, More. **Done**, bar what waits on others. A tab's owner answers `Part::panel_tab`, which says whether it shows, its count and whether it can refresh, and draws at `Place::Panel(tab, session)`; the reader's Refresh reaches it as `Action::RefreshPanel`. A section of More draws at `Place::More(section, session)`. `Place::PanelToggle` is the titlebar's far end: Open in over the Files view, then the toggle or the pull request that stands in for it. Left to the shell: the sheet, its width and drag handle.

For `tools`: an agent's task list is `kit::todo_list`. For `sidebar`: `kit::Swipe` is `src/swipe.rs`'s state machine for both, and `Action::Tick` plays the click.

From `shell`: answer `RightPanel` even while it is shut, which the frame hides.

Files: `components/RightPanel.tsx` `components/MorePanel.tsx` `components/PlanPanel.tsx` `components/AttachmentsPanel.tsx` `components/chat/TodoList.tsx` `lib/plan.ts` `lib/olderMedia.ts` `lib/sidebarAuto.ts` `lib/tick.ts`

### runs

`parts/runs` · needs `turns` · [cases](port/right-panel.md) · 506 lines

Subagents and background tasks: the list, one run read in a tab, stop and stop all. **Done.** Which are open is `app.runs`: its `tabs(session)` and `lit(session)` are for the titlebar, `app.close_run` for their ✕. The chat opens one with `Action::OpenRun`, More draws the list as `Place::More(More::Runs, id)`, and a bot's Tasks tab draws rows as `Place::RunRow` under `kit::fold_heading`. A tab's prompts and replies ask `Place::Work` and are drawn plainly until something answers.

Files: `components/SubagentPanel.tsx` `components/SubagentView.tsx`

### changes

`parts/changes` · needs `code` `prs` · [cases](port/changes.md) · 1,779 lines

The Diff view and the panel's changes. **Done**. Its diffs are `ui_code::diff_view`: `.pane(split)` in the view, `.bare()` in the panel, whose list frames its own rows. A bot row's Diff tab is the view keyed `pick:<tab>:<session>`, led by `Place::PickHead`. React hides these screens and here one that is left is gone, so each remembers its scroll. The panel reads only while `nav.panel` is Changes, and the store finds the turns above the held ones (`watch_writes`, `older_writes`).

For `splits`: ⌘⇧←/→ goes to the Diff views on screen first, so Files or a doc beside one never steps, where React steps every view up.

Files: `components/ChangesPanel.tsx` `components/changes/ChangesView.tsx` `components/changes/CommitMessage.tsx` `components/changes/DiffPane.tsx` `components/changes/FileList.tsx` `components/changes/HistoryList.tsx` `components/changes/Note.tsx` `hooks/useChanges.ts` `hooks/useRepo.ts` `lib/changes.ts` `lib/commit.ts`

### files

`parts/files` · needs `code` `open-with` · [cases](port/files.md) · 1,565 lines

The Files view. **Works**: list, filter, tree, resize, code, pictures, video, folders, rendered markdown, saved tabs, live re-reads. The viewer is `virtual_rows` over `ui_code::FileColours`, the diffs' own colours, not `rune-kit-core`'s `CodeView`, which leaves windowing a long file to its caller. `App::files_shown` is the files on the main sheet, a bot row's lit pick too. The open files are `store.files`: read them there, change them with `Action::File` and `Action::OpenFile`. Left to others: editing (`docs`, at `Place::FileDoc`), the tab row (`tabs`), a file in a split (`splits`), file icons (`icons`).

**Not as the React app, on purpose**: a plain click on a file in a bot's task, lit in the bot's row or in a card there, opens a tab in that row beside the task, as one in the bot's own chat does. A markdown file goes to the Docs panel from either. Going to the file and back is a change of session, so the task's opened rows fold and a video starts over. 0.52.3 opens it over the task, with no tab. The machine has no say. With ⌘ or Ctrl a file here goes to the reader's editor, and one on another machine still opens in Dray, as in the React app. A video that won't play logs the player's own error. On a Mac that is any webm, ogg or mkv, which AVFoundation refuses.

Left here: a code file's scrolled spot is kept per session and not per file, so one opened over another that was scrolled can start part way down; code has no sideways bar; a new task does not end the view, so its video keeps playing; `watch_docs` is never sent an empty list; a markdown file goes through `ui_markdown::markdown_doc`.

A pick in a split card has a `scope()` of its own, `pick:<id>`, so two on screen keep their trees and watches apart; `turn()` stops one reading while its group is not lit. For `bot-panel`: ⌘⇧←/→ reads only the session on screen.

From `shell`: `src/resize.rs` can go for `ui_base::resize`, whose `taken_by` counts the panel's real width. The view loses its scroll place when it is left, until `arrive` and `leave` follow `app.nav` in `Part::frame` rather than the mount; then add it to `keeps` in `parts/shell`.

Files: `components/files/FilesView.tsx` `components/files/FileTree.tsx` `components/files/FileViewer.tsx` `hooks/useOpenFiles.ts` `lib/fileTree.ts`

### docs

`parts/docs` · needs `markdown` `editor` · [cases](port/docs.md) · 1,092 lines

A task's documents, read and edited beside the chat, and markdown in the Files view. **Done**, over a stand-in for the rendered page (`markdown`, which brings the panel's links and the section-by-section mount).

`crates/docs` (`ui-docs`) holds the drafts and the editing controls. This part answers the panel (`panel_tab`, `Action::RefreshPanel`) and `files` (`Place::FileDoc`, `Action::FileRead`, and a close it holds while there are edits). `bot-panel` keeps a Library doc under `library_key`. `tabs` draws `tab_icon`; `right-panel` and `splits` draw `controls`.

`Action::OpenFile` does not say who asked, and React does: a chat's link to markdown opens here, and one from the Files tree or a document in it opens in Files. This part tells them apart by the view on screen, so a markdown link pressed in the panel while Files is up opens in Files.

Files: `components/DocsPanel.tsx` `components/DocEditing.tsx` `hooks/useDocs.ts`

### terminal

`parts/terminal` · needs `term` · [cases](port/terminal.md) · 740 lines

Terminal tabs over the server's PTYs: offsets, gaps, acks, sleep. **Done**, on the emulator `app/src/emulator.rs` hands it with `use_engine`. The tabs live in `store.terminals`; the titlebar reads them there and asks with `Action::Terminal`. Left: links forwarded from another machine, and terminals on one, once the app holds more than one connection.

Files: `components/TerminalPane.tsx` `lib/terminal.ts`

### browser

`parts/browser` · needs `pages` · [cases](port/browser.md) · 3,459 lines

The browser's own chrome: tabs, address bar, start page, device bar, Settings' tab, and what a page asks of the reader. **Done**, on the engine of `pages`. A build with no engine has no browser: `chromium_status` stays unanswered, so `ui_base::Engine::here` is false, ⌘T, both + menus and Settings' tab leave it out, and a link goes to the system browser.

- `src/calls.rs` is every call and `src/web.rs` what is remembered: tabs, blanks, sizes, shares.
- **`src/engine.rs` answers those calls**, as Tauri does in the React app: `browser_*` and `chromium_*` through `Part::answer`, and the same events back. `strip.rs` is every session's tabs, `page.rs` a tab's page in its pane, `lend.rs` what agents drive it through. `history.rs` and `profiles.rs` are the Tauri app's own, compiled in by path. Everything is under `<Dray's home>/pages`, beside the Tauri app's `browser` and never in it.
- **With the window out of sight every page is told it is hidden** (`engine::seen`), so none keeps drawing. `shown` keeps its tabs, or they would be discarded, and an agent's steps still wake a page.
- The engine is lent to `browser-control` right after launch, not once Chromium is ready: until then an agent is told how far the download is, as in the Tauri app. `engine::find` has it either way.
- `src/prompts.rs` draws `alert`, `confirm`, `prompt`, "Leave site?", a site's password and its permissions over the page alone. Chromium draws the dialogs in the React app and this engine draws none. An answer counts once the question was up for half a second. An agent never answers a dialog: it stays up for the reader, as in the Tauri app, and the verb under it fails after its own 30 seconds. Nor can it close the tab meanwhile, which would answer for them, and such a tab is never discarded. A password or a permission wanted while a verb runs is turned down. A page that wants to notify is turned down: the React app never asks, and nothing here would show it.
- **A tab whose page asks before leaving stays until the reader answers**, whoever closes it: the ×, ⌘W or an agent. `engine::ask_to_close` asks the page, `browser_asks` puts the tab back in its row, and Leave closes it. Cancel says `browser_kept`. After an agent's close the question waits in its own tab, the reader is not moved, and every verb on that tab says at once that the page is asking. Once the reader answers Leave the tab counts as closed by the agent, so its next verb doesn't bring it back; Cancel takes that back (`automation::kept`). Settling a task closes its tabs unasked.
- **A page that crashed says so in its place**, laid out as a stopped server's page is (`stopped::crashed`), until the tab has another document: `Pages::crashed`, since the engine's own `page_crashed` outlasts a reload of `about:blank`. Every verb an agent tries on it is refused at once, but those that load a page and those that ask nothing of one (`on_dead` in `browser-control`).
- **A link clicked with the middle button, Ctrl or ⌘ opens in a tab behind**, with Shift in front (`popped_up`). The page opens it, in our engine's `open_link`: an address the app loaded would count as typed, and send another site its `SameSite=Strict` cookies and no `Referer`. One opened behind has no opener, so either tab may sleep. An engine built before this shows it in front, loaded as typed.
- That close is `Page.close`, which our engine passes on. An engine built before it refuses, and the tab then closes unasked.
- `src/page_menu.rs` is the page's right-click menu, for the same reason. Undo, Redo, Print… and View page source are our engine's (`menu` in its `src/dray.rs`), so another engine's menu goes without.
- `src/engine/settled.rs` closes the pages here of a task settled on another machine.
- `src/engine/purge.rs` deletes the folders of sessions: 5 seconds after a settle, and at launch those of no active session, once `store.lists_read` has every server. `machines` must fill `servers.remotes` before the first list lands, or a task on a machine nobody named yet loses its own profile.
- `src/engine/files.rs` writes that list and drops a closed session's pick away from the window's thread, in order. The quit waits for it.
- The engine opens http(s) without a password in the address, and `about:blank`. `refused` in `engine.rs` says so for the rest, ahead of the client, which would only drop them.
- **While a page keeps painting, `Part::frame` asks for the next frame at once** (`Pages::painting`): the window's clock otherwise stops after each picture and starts again a frame late, so a film lost one picture in three. A caret, a still page, a tab off screen or a covered window lets it stop.
- **`tell_tier` tells the engine how the window is drawn**, before each frame and again as a page is drawn. On a machine with no graphics driver a page then comes as a plain picture; as a GPU's surface, Rune holds back the whole frame and the tab stays blank. Left: with no driver Rune takes a minute to settle, and an engine started before that keeps its slower start-up flags, though its pages show. And a window that loses its GPU for good starts the engine again once, which reloads open pages by address.
- `src/icons.rs` loads a page's icon as it comes on screen, off the UI thread, and keeps 128.
- Its tabs reach the titlebar through `Part::tabs` and `Part::tab`; the row owns their order, ⌘W, ⌘⇧T and the Duplicate menu. A new tab's cards are `app.turns()`, pressed as `Action::Turn`.
- `Browser` sits above `Tabs` in `PARTS`, so it can keep ⌘T from the row while there is no engine.
- A page is composited, laid out at the size its place is given, so nothing hides or freezes it under a menu or a break as React must.
- `NewTaskBrowser` (`crates/base`) is the New task page's browser. The task sent from there takes its id on `Sending`, and its tabs with it; a failed send gives it back.
- **Extensions** are the reader's alone. `crates/pages/src/extensions.rs` fetches one from the Chrome Web Store, checks that the store signed it and says what it may do; `src/engine/extend.rs` answers `browser_extension*` and opens the tabs one asks for; `src/extensions.rs` is Settings' list and each one's page, and in the bar the pinned ones, the menu of all, which with none on leads to the store and to Settings, and the popup.
  - One that is on runs in every profile, a task's new one included, and keeps apart what it saves in each.
  - **A change to the list loads no page again** (`Pages::run_extensions`): a page keeps what it has of an extension until the reader loads it again, as in Chrome. With no page open the engine starts again instead.
  - In Settings a store link is pasted in a dialog (`Adding::pasting`), which then asks.
  - **On an extension's store page the bar has Add to Dray** (`offer`), with the question under it. It is in the bar and not in the page, where an agent could press it. An agent can open a store page, but not read it or act on it. What was asked in the bar is `Adding::at`; Settings never shows it.
  - Pins are `pinned-extensions.json` beside the list, which the engine never hears of.
  - **A page an extension filled a password into is closed to agents** until it is left (`Tab::filled`, `FILLED` in `crates/base/src/pages.rs`). They see its site and nothing more. A recording of it ends there, as the reader has to see the page to send the form. The engine is what holds them off; the app refuses first, to say why. In a page an agent ran `eval` in, the fill is what is refused, and the bar says to reload.
  - An agent sees none of it. `lend.rs` leaves out an extension's tabs, and the engine refuses its pages, its frames and a picture with one in it.
  - Left: updates (the store link again takes the newest), their keyboard shortcuts, side panels, notifications and rows in the page menu, and apps they talk to on the computer.
- **Try it** on an engine built with `crates/pages/engine/build.sh`: set `OPENCODE_BROWSER_ENGINE_SOURCE=file://…/index.json` and `OPENCODE_BROWSER_ENGINE_TRUST=local`, which debug builds read as they run.
- Left: a permission lasts as long as the site is visited: there is no page yet to take a longer one back.
- Later: `Action::OpenUrl` cannot ask for the system browser; `watchers` looks up a bot's chat every frame; a tab icon's whole address is hashed on each draw; visits are kept per session for good.

Files: `components/browser/*` `components/settings/BrowserSettings.tsx` `lib/browser.ts` `lib/history.ts` `lib/newTaskBrowser.ts`

### browser-control

`parts/browser-control` · needs `pages` `wire` · [cases](port/browser.md) · 0 lines

What agents drive: the `dray browser` verbs, screenshots, recording. **Done**, on the tabs `browser` lends. The verbs are the Tauri app's own `automation.rs`, compiled in by path and never copied, over [`Pages`](crates/base/src/pages.rs): what it asks of the browser, in 15 calls.

- **`browser` lends its tabs** with `app.lend_browser` at launch. In a build with no engine the server runs headless Chromium. A server that has a host asks it more than that, and what no part keeps is an error rather than the server's own answer. `App::asked` answers those about servers, `show_session` and `selected_session`; `dictation` answers the Island's. Only `dray --serve` asks its app: a `dray-serve`, which `./scratch` runs, ignores the offer and uses headless Chromium.
- **What the engine did by itself** goes to `app.browser_said`: a tab changed, a new document, a console line. The verbs wait on these.
- **The pane listens for** `browser_driven`, `browser_shooting` and `browser_recording` in `Part::event`, shaped as React's are. A shot asks `Pages` to hold the frame on screen, so there is no still to draw and nothing to acknowledge.
- **It discards idle tabs too**, since only it knows which are driven or filmed. The pane must not. How long each kind of tab gets, what a running turn holds and what too much memory does (`ui_pages::memory`) is in [browser.md](../desktop/docs/browser.md).
- **Try it on a real page** with [`examples/drive.rs`](parts/browser-control/examples/drive.rs), a small `Pages` over OpenCode's engine.
- Left: in `screenshot --full`, an open `<dialog>` or popover hangs off the screen and not the page, so it shows in every screenful. No test runs the capture's JavaScript; `drive.rs` does, by hand.
- **The app offers to host from its first hello**, with the browser where a part says it `browses`: `browser`, in a build with an engine.

Files: none

### pulls

`parts/pulls` · needs `prs` `markdown` · [cases](port/pulls.md) · 1,447 lines

The pull requests page. **Done**, over stand-ins:

- `src/prs.rs` and the calls in `src/reads.rs` go once this page asks `prs`.
- `Place::PullBody` draws the pull request itself, and sends `Action::PickComments` as its boxes are ticked.
- `Place::StartModel` draws the start box's model picker and `Place::StartMachine` its machine picker, whose pick comes back as `Action::PickStartMachine`. A task starts on the machine picked, in its checkout or cloning the repo there.
- `src/lists.rs` (state icon, counts, task chip) and `src/missing.rs` (the missing `gh` card) belong in shared crates once a second part needs them. The issues page starts tasks from the same box, `src/start.rs`.

From `pr-panel`: the pane's own Refresh is `Action::RefreshPanel(PanelTab::Pull)`, and what it read is `ui_prs::prs(app, PAGE_VIEW)`, so the pane needs no read of its own. Until it does, an open pull request is read and polled twice. A write in the body reaches the list through `Action::PullWritten`.

From `shell`: draw the pane at `Place::Detail(Page::Pulls)` instead of beside the list, `None` while nothing is picked. `right-panel` draws its head and toggle, and the frame its sheet, handle and width. The page unmounts when it is left, which is what stops its reads, so put its scroll back as `issues` does (`back_to`).

Files: `components/PullsView.tsx` `components/PullDetail.tsx` `hooks/usePrSearch.ts` `lib/prInbox.ts`

### pr-panel

`parts/pr-panel` · needs `prs` `markdown` `open-with` · [cases](port/pulls.md) · 1,192 lines

A task's pull request in the panel: checks, reviews, merge. **Done.** It fills `Place::Panel(PanelTab::Pull, …)` and `Place::PullBody`, answers `panel_tab`, takes `Action::RefreshPanel`, and keeps the selected task's branch read whether or not its tab is open.

The pull requests page shows the same body, with a box on each comment.

Left: `src/missing.rs` is the card for a missing `gh` or `glab`, and `pulls` and `attach-project` each have one of their own: share this one, with `attach-project`'s balanced lines. React also reads the sidebar's marks again as a turn ends (`App.tsx:2637`), and nobody calls `ui_prs::refresh` for it yet. The rows scroll without `Theme::scroll_bar`. A redraw runs its regexes over every comment, so memoise the cards if hundreds are slow.

Files: `components/PrPanel.tsx`

### issues

`parts/issues` · needs `issue-data` · [cases](port/issues.md) · 1,604 lines

The issues page, and starting a task from an issue. **Done.** It answers `Place::Detail(Page::Issues)` for the panel beside it, and draws `Place::TrackerSwitch`, `FirstTracker`, `Issue`, `StartModel` and `StartMachine` from the parts that own them. The box in `pane.rs` is the one `pulls` has in its `start.rs`: one of them should move to a crate, before a third. For later: `later()` in `start.rs` could be `App::after`; `server_of` and `is_pull` repeat `ui_store::place` and `ui_prs`.

Files: `components/IssuesView.tsx` `components/IssueStart.tsx` `lib/issueStart.ts`

### issue-panel

`parts/issue-panel` · needs `issue-data` `markdown` · [cases](port/issues.md) · 1,136 lines

One issue: body, comments, files, filing a new one. **Done.** Its data is `ui_issues`': `Spot::Task` for a session's tab, `Spot::Page` for the issues page's pick, which that page sets with `pick_issue`. A Linear upload in a description is drawn by `src/asset.rs`, which `ui-markdown` hands the pictures and links to (`swapping`). A description's other links and pictures are drawn plain, as React's are (`plain`); a comment's are a chat's. A file's download asks where to save it.

Files: `components/IssuePanel.tsx` `components/IssueAsset.tsx` `components/trackers/CommentBox.tsx` `components/trackers/NewIssueDialog.tsx` `lib/newIssue.ts`

### settings

`parts/settings` · needs `settings-rows` · [cases](port/settings.md) · 2,081 lines

The Settings page's frame, and Appearance, Composer and About.

**Done.** A tab's part answers `Place::SettingsTab(id)`, and puts controls beside the title with `ui_settings_rows::header_action`. Settings covers the window, so `Settings` is first in `PARTS` and only `APP_WIDE` chords work under it. It hears Escape before any other part does, so a tab that wants Escape (a chord being recorded, a name field) takes it on its own element, not in `Part::key`. The Browser row shows once `browser` answers `chromium_status`. What overflows gives its scroll bar 8px, as in a browser.

Left, from the sweep beside React: a dialog's buttons don't stack in a window under 640 wide, and its fields stay 14px there, where React's go 16; `cloud-bots` says "This Mac is not connected" on Linux too.

Files: `components/SettingsPage.tsx` `components/ThemeSwatches.tsx`

### bots

`parts/bots` · needs `faces` `pickers` · [cases](port/bots.md) · 535 lines

Making, editing and deleting a bot, and opening the first one as the app starts (`launch.rs`), or as the Feed is turned off while it is up. **Done.** The plan, the machine, moving a bot and its sign-ins are `ui_cloud`'s.

**Cloud is offered** to a reader signed in to Dray, as in React. Its checkout takes real money, and making a bot there was never tried from this app.

The new bot dialog and the sign-in after a move call `ui_signin::dialog::forget` in `on_close`, since React mounts a fresh one each time.

**An agent signed out where a new bot will run is signed in before it is picked** (#2834), which React doesn't do. `form::read_sign_ins` asks that machine as the form opens, as its server changes or comes up, and as the window comes back; no answer marks and holds nothing. A press on a marked agent, or Create on one, opens the sign-in; the agent chord goes past it. OpenCode runs its free models with no sign-in, so there it is the model that is signed in for: no mark, and a pick of (`PickModel`) or Create on one its server doesn't list as `free` opens the sign-in. An agent added over ACP is left out: its sign-in is a terminal, which this dialog can't show.

**One not installed there goes the same way** (#2894): the sign-in installs it first. Missing is what that server's `agent_availability` says (`store.missing_on`), so one that hasn't said holds nothing. An added agent can't be installed from here, so Create gives the server's reason and makes no bot.

Moving a bot is `Cloud::move_bot` (`crates/cloud/src/moves.rs`, for `lib/botMove.ts`), and what is half written to it goes along: `Part::take_unsent` and `put_unsent`, which this part answers. It keeps up with the text by `Typed` and `Compose`, and the files are `ui_attachments`'.

Files: `lib/botMove.ts` `components/NewBotDialog.tsx`

### updates

`parts/updates` `crates/updates` · needs `kit-controls` `markdown` `cloud` `faces` `pictures` · [cases](port/updates.md) · 1,541 lines

The app's and servers' updates, What's New, the star card, the quit dialog. `crates/updates` holds what other screens read or drive: the updater's state and channel, the changelog, servers behind on theirs. The part draws, and takes `Action::Quit`, `CheckForUpdates`, `CheckUpdates`, `InstallUpdate` and `Merged`. `desktop` does the quitting: the dialog answers it with `confirm_quit` or `dismiss_quit`.

Fetching and installing are `part-updater`'s, in [packaging](packaging/README.md#updates), which answers `check_update` and `install_update` and reports through `updater::report`.

Left: `updater::blocked` repeats `turn_running` in `parts/settings/src/about.rs`; `crates/updates/src/star.rs` repeats the core's `star.rs`, which is behind `desktop`, on the same file.

Files: `components/UpdateRow.tsx` `components/ServerUpdateDialog.tsx` `components/WhatsNewCard.tsx` `components/WhatsNewPage.tsx` `components/BotFacesArt.tsx` `components/Stripes.tsx` `components/QuitDialog.tsx` `components/StarCard.tsx` `components/changelogText.tsx` `hooks/useUpdater.ts` `hooks/useQuitAtOnce.ts` `hooks/useStarPrompt.ts` `lib/changelog.ts`

### dictation

`parts/dictation` · needs `composer` · [cases](port/dictation.md) · 1,081 lines

The microphone button, its beam, dictating into the composer. The engine is Rust in `src-tauri`, app-only.

The button and the shortcut are `parts/dictation`. What they do is `crates/dictation`, which the composer reads too: `recorder` is `useRecorder`, and `engine` compiles the desktop's own capture, live decode, model and `session` by path. `session` is the one that knows TinyASR's library from transcribe.cpp. The part answers the app's own transcription commands (`Part::answer`), so `dictation-settings` asks with a plain `app.call`. Dray Island dictates through `Part::host` and `engine::answer_host`: one recorder, two clients, and neither may stop the other's.

**The new task page's light is the page's own, unlike React's**, which keeps it in the box, as chats do here too. All of it is in `kit/src/beam.rs`: `page_beam` is the page's, `voice_beam` the box's, and `agent_beam` is for `tabs` and `pages`.

- It lies behind the page (`Place::Backdrop`), and only while the words are for that page's own draft.
- It hears through `level::Ear`, which learns the room's own noise: in silence it rests as a faint band at the foot. `level::Crest` moves its top.
- With the holiday scene up it rises from just under the snow's edge (`ui_base::holiday::horizon`).
- **Words landing there send the light up the page in one wave** (`kit/src/wave.rs`), in the glow's own colours. It starts once the words are written, which the glow waits for as it does in silence, bends what it passes and shows the words as it does. `ui_base::landing` holds it, and `new-task` and `composer` each draw their share. The words are in the draft before the wave shows them, a key pressed ends their part, and reduced motion has none. `DRAY_LANDED=0.4 ./snap app voice-landed` draws it that many seconds in.
- `DRAY_VOICE=1` in a dev build dictates a made-up voice, with no microphone. `./snap app voice-new-task-loud` and its neighbours draw it.

The composer hides Send while `Part::dictating` says so and offers Esc through `Part::typing_key`; the draft is followed by its `Typed` and `Compose`.

Files: `components/composer/DictateControl.tsx` `components/browser/AgentBeam.tsx` `hooks/useTranscription.ts` `lib/voiceLevel.ts`

### sign-in

`parts/sign-in` · needs `kit-controls` `wire` · [cases](port/onboarding.md) · 755 lines

The account gate and its nudge. **Done.** It takes the window through `Part::cover`, over the app or instead of it; onboarding, drawn above it, does the same and sends `Action::Uncovered` when it ends. Ask for the gate with `Action::SignIn`, say a sign-out is the reader's own with `Action::SignedOut`; it hears of a task's merged PR through `Part::pulls_read`. A debug build has no gate unless `VITE_DRAY_SIGN_IN=1`. Left to onboarding: the mute button (`Place::MuteButton`).

Files: `components/AccountGate.tsx` `components/SignInGate.tsx` `lib/signInGate.ts` `lib/signInNudge.ts` `lib/gateKeys.ts`

### holiday

`parts/holiday` · needs `theme` · [cases](port/holiday.md) · 2,644 lines

The Christmas scene. **Done.** The frame draws its scene, over the voice's glow, and `new-task` its foot. It says where its snow ends in `ui_base::holiday::set_horizon`, which the glow rises from. The days and the pref are `ui_base::holiday`, which `Holiday mode` in Settings sets. It waits on `composer`: draw `Place::OnWordmark` over the 120×40 wordmark, and send `Action::Lies` with where the whole form (wordmark, toolbar and box) and its open list lie, `None` once gone.

`examples/live-holiday.rs` runs it in a window of its own until then; `DRAY_HOLIDAY=moves` or `still` picks the version.

Files: `components/Holiday.tsx` `components/holiday/*` `hooks/useHoliday.ts` `lib/holiday.ts`

### breaks

`parts/breaks` · needs `kit-controls` · [cases](port/desktop.md) · 690 lines

Done. The break screen, over the whole window, and the clock that raises it.

`crates/breaks` holds what Settings' Breaks tab (`settings-extras`) draws too: `CARDS`, `tile`, `BreakSettings`, `INTERVALS`; its Preview is `ui_breaks::set_due(app, true)`. The browser hides its page while `ui_breaks::is_due(app)`.

Files: `components/BreakOverlay.tsx` `components/breakScenes.tsx` `lib/breaks.ts`

### telemetry

`parts/telemetry` · needs `base` · [cases](port/desktop.md) · 345 lines

Analytics and error reports. **Works**, and draws nothing. Count something with `App::report` (`crates/base/src/report.rs`), never by calling the server: that would go round `DRAY_NO_ANALYTICS`. It covers `trackFeature`, `trackSignInGate` and `trackOnboarding`; the part that owns the moment asks. Failed calls and a day of use are heard here on their own. `trackRenderError` and the script errors are one panic hook, the core's.

Every event says `app: rune` and this app's own version, which `main` tells the core before anything else (`dray_core::about`). The Feed's numbers go from this process, as its launch does. What else the window counts goes through its server, so while the installed app's server finishes a turn there, those say that app's.

A failed call comes with its arguments whole, and `add_server`'s hold a token. Only `cloud_api`'s method and path are read off them; keep it so.

Left: where another app refuses a Windows shutdown, this one runs on with its crash marker already gone, so a later crash in that run isn't reported.

Files: `lib/analytics.ts` `lib/scriptErrors.ts`

## Wave 3: on top of the screens

These sit inside, or act on, a wave 2 screen. Start one once its needs are merged, or build it against the stand-in and finish after.

### splits

`parts/splits` · needs `tabs` `transcript` `composer` · [cases](port/tabs.md) · 893 lines

Two chats side by side, dropping one on another, the grid; and a tab dragged out of the row into a card. **Works**: the grid, its headers, keys and drags, the drop zones, the cards and the gaps between them. What a split is lives in `crates/splits` (`ui-splits`), since the sidebar, the tab row, Files and the composer read it too.

Every tab in a card stays mounted, a sibling of the main card, so it keeps its place while its group is not lit; its body is drawn again only once it is. A new kind of tab needs only `Place::TabBody`. While the settled list is up (`nav.settled`) there are no groups, as in React.

`shell` asks for the cards and gaps one at a time, `Place::SplitCards(session, left, n)`, until there is none. What a view in a card should stop doing while its group is not lit, it asks of `panes.rests(row, key)`, as `changes` does.

`Store::set_panes` takes everything on screen beside the open task, and this part alone calls it: a crew's cards and a bot's earlier chats must join `on_screen` there, or each would wipe the other's.

Files: `components/SplitView.tsx` `components/SplitPanes.tsx` `lib/splitPanes.ts` `lib/dragSession.ts`

### handoff

`parts/handoff` · needs `composer` `prs` · [cases](port/handoff.md) · 749 lines

The row of next steps above the composer, and its settings. **Done.**

- `actions` is the rules and the stored row (`ade.handoff`), `status` when git is asked, `row` and `settings` the two drawings.
- `ui_prs::work_status` holds git's answer about a checkout, read here for the session on screen. `pr-panel` still makes a read of its own, and has its own copy of the bot-or-scratch rule in `status::no_repo`: both belong in `ui_prs` once it moves over.
- Untested: a pointer that crosses the shut row in under 150ms, and the row shutting when its focused button goes.

Files: `components/composer/HandoffRow.tsx` `components/composer/handoffIcons.ts` `components/settings/HandoffSettings.tsx` `hooks/useHandoffConfig.ts` `hooks/useWorkStatus.ts` `lib/handoff.ts`

### bot-chat

`parts/bot-chat`, `crates/talk` · needs `transcript` `turn-rows` `faces` · [cases](port/bot-chat.md) · 1,914 lines

A bot's chat, as a messenger: bubbles over every session the chat has been held in, reactions, replies, the lines naming who was messaged, what the bot learned, and its welcome. **Done.** It takes `Place::View(View::Chat, …)` for a bot's session, and leaves one its server never answered for to the transcript's skeleton.

What a message can carry is `ui-talk`'s, for `transcript` to share: `said` (the reader's bubble), `queued`, `reply_beside`, `reply_quote`, `reply_strip`, `react_button`, `reaction_badge`, `party_chip`, `icon_chip`, `swipe_reply` and `lit`. Call `ask_commands` as a chat comes on screen, and `fold_all` when it is left and come back to.

The reply being written stands as it will land: its buttons' room beside it, the time over it.

It draws `Place::Waiting` after the waiting prompts. `Action::LightTask(task)` jumps to the bot's reply about a task.

Runs of lessons and of started tasks fold as messages to tasks do, which React does not do. `src/run.rs` holds what is open.

A routine that did not get through is a line of its own (`Item::Routine`), which counts itself while the same thing goes on happening. It names the routine with `ui-talk`'s `icon_chip`, pressable while `app.routines` holds it.

Left:

- `transcript` takes replies, quotes and the jump from `ui-talk`, and still draws the reader's bubble itself: `body` and `ui-talk`'s `said` are nearly one, as are the two scrollers.
- `bot-cards`: a merge card counts the reader's messages in its own session alone, so one from before an agent switch doesn't fold by itself.
- `mentions`, `composer` and `ui-talk` each read `list_slash_commands` for themselves. One list would do.
- The jump to a task's reply lands at once; React glides. Rune glides to a row's middle or to the end, not to a place.
- A swipe can't tell that natural scrolling is off, and over a table or code that has nothing to scroll it does not reply.
- Dates are in English alone.

Files: `components/chat/BotTranscript.tsx` `components/chat/BotWelcome.tsx` `components/chat/PartyChip.tsx` `components/chat/Reactions.tsx` `components/chat/Replies.tsx` `lib/botTranscript.ts` `lib/reactions.ts` `lib/replyTarget.ts` `lib/swipeReply.ts` `lib/emojiInk.ts`

### bot-waiting

`parts/bot-waiting` · needs `composer` `faces` · [cases](port/bot-chat.md) · 1,109 lines

"Waiting on you" above a bot's composer: questions, stalled tasks, subtasks. With it what each bot is told of its stalled tasks, and the notice that they wait. **Done**, for one server.

From `bot-chat`: draw `Place::Waiting` after a bot chat's waiting prompts. `transcript` draws it over a task chat's open cards.

A row is replied to with a swipe, `ui-talk`'s.

Waiting on others: `machines` brings what is held for one that is down (`server_card` takes it) and `store.offline`.

`App::settle_merged` is what follows a merge, for every Merge that settles its task: it asks before unsaved work goes with the worktree. `attach-project` holds one such question, so of two merges close together only the second is asked about.

Files: `components/chat/BotReply.tsx` `components/chat/Subtasks.tsx` `components/chat/StalledTasks.tsx` `hooks/useStalledTasks.ts` `lib/stalled.ts` `lib/serverStalls.ts`

### bot-cards

`parts/bot-cards` · needs `prs` `issue-data` `turns` · [cases](port/bot-chat.md) · 918 lines

Merge and issue cards posted in a bot's chat, and the loop that posts a merge card once a task's pull request is ready. **Done.** What a button says to a task's own agent is `ui_base::to_task`, for `bot-tasks` and `sandbox-bases` to share: `App::send_to_task`, `fix_conflicts_prompt`, `base_fix_prompt`, `fix_asks`. A button that starts a task calls `App::start_task` (`ui_base::new_task`); `pulls` still has its own copy of those picks.

Waiting on others: `tabs` takes `Action::OpenTask`, which opens the task alone until then; `bot-waiting` calls `record_fix_ask` and `prune_fix_asks`, as `useStalledTasks` does.

Left: a merge from a card and one from the Tasks tab each tidy the worktree on their own (`removingWorktrees` in React is one set for both), so doing both at once can report a cleanup that worked as failed; the pull request's state icon and `checks_running` are drawn here, in `pulls` and in `bot-tasks`, and belong in `ui_prs`; scrolling a card away drops an open Confirm and a picked method.

Files: `components/chat/MergeCard.tsx` `components/chat/AutoMergeHint.tsx` `components/chat/IssueCard.tsx` `hooks/useAutoMergeCards.ts` `hooks/useFixAsks.ts` `lib/mergeCard.ts` `lib/autoMergeCard.ts` `lib/autoMergeHint.ts` `lib/issueCard.ts` `lib/sendToTask.ts` `lib/baseFix.ts` `lib/fixConflicts.ts`

### bot-tasks

`parts/bot-tasks` · needs `prs` `faces` `store-index` · [cases](port/right-panel.md) · 830 lines

A bot's Tasks tab and the crew beside a chat. **Done.** Rows and cards read `ui_prs` marks, so they stay bare until `pulls` watches the repos. Settling is `notices`' (`Action::Settle`). What waits: `right-panel` counts the tab with `counts`, `tabs` takes `Action::OpenTask`, and `bot-panel` draws at `Place::BotRuns`. See it with `./snap bot-tasks`. Subtasks past the first 3 fold behind "Show all N", which React does not do.

Files: `components/TasksPanel.tsx` `components/Crew.tsx`

### bot-panel

`parts/bot-panel` · needs `settings-rows` · [cases](port/bots.md) · 1,164 lines

A bot's routines, runs and library. **Done.** A Library doc is edited through `ui-docs`. Its sections draw at `Place::More(Library | Routines | Detail)`, its runs at `Place::BotRuns(session)`, each row being `Place::RunRow`. It keeps `app.routines`, the ids of the routines it lists, and `Action::OpenRoutine(id)` opens one's details in the More tab. **right-panel** asks `panel_tab(More)` whether the bot has anything there, and draws `Detail` in place of every section while it answers. Left: a routine saved, closed and reopened before the save lands loses what was typed since; a change from the server between a keystroke and the next frame drops that keystroke (`follow` in `state.rs` trusts `touched`); `live`, `stop` and `stop_all` repeat `parts/runs/src/list.rs`, and `follow` in `lib.rs` the `open_link` of `bot-cards`.

Files: `components/BotRuns.tsx` `components/RoutinesSection.tsx` `components/LibrarySection.tsx` `hooks/useLibrary.ts` `hooks/useRoutines.ts` `lib/library.ts` `lib/routines.ts`

### settings-spaces

`parts/settings-spaces` · needs `settings-rows` `store-index` · [cases](port/settings.md) · 937 lines

Shortcuts, Spaces and Projects. **Done.** `OpenSettings("spaces/new")` opens Spaces with the name field up. A server answers a project write with its own projects alone, so land one with `app.land_projects(server, …)`, never `store.land_projects`. See it with `./snap settings-spaces`. Its Bots list files a bot as Projects files a project, through `store.set_bot_space`; a bot whose server says no `takesSpace` gets no menu.

The chords and digit rows are `ui_base`'s: change them with `set_chord`, `set_digit_mods` and their like, since writing `ade.shortcuts` moves no key before the next launch. For later: `src/space.rs` repeats `parts/sidebar/src/scope.rs`, and `src/servers.rs` repeats `ui-cloud`.

Files: `components/settings/ShortcutsSettings.tsx` `components/settings/SpacesSettings.tsx` `components/settings/ProjectsSettings.tsx`

### settings-extras

`parts/settings-extras` · needs `settings-rows` `markdown` · [cases](port/settings.md) · 801 lines

Import, Changelog, Island, Labs and Breaks. Labs holds the Feed's switch on every platform, which React has not, and the island's two experiments where there is an island. Island, Labs and Breaks live inside `SettingsPage.tsx`. **Built.** Import lists every machine in `app.cloud`. The Shortcut row shows the island's saved key once `island_prefs` answers `island.key`.

The Breaks tab draws from `ui_breaks`: `CARDS`, `tile`, `BreakSettings`, `INTERVALS`. Preview is `ui_breaks::set_due(app, true)`.

Files: `components/settings/ChangelogSettings.tsx` `components/settings/ImportSettings.tsx` `lib/importSessions.ts` `lib/island.ts` `lib/islandCapture.ts` `hooks/useIslandVoice.ts`

### dictation-settings

`parts/dictation-settings` · needs `settings-rows` · [cases](port/dictation.md) · 556 lines

Settings' Transcription tab: models, where they run, the microphone. **Done**, with `useTranscriptionSettings` from `hooks/useTranscription.ts` in `state.rs`.

The microphone list, `select_transcription_device`, `set_transcription_mute` and `set_transcribe_on` are answered by `dictation` in the app, as Tauri's app does. Another server's models are read and changed there.

Not in React: TinyASR's row has a language select ahead of its scores. A pick is `select_transcription_language`, then `download_transcription_model` where that language's pack isn't on disk.

Files: `components/settings/TranscriptionSettings.tsx`

### accounts

`parts/accounts` · needs `settings-rows` `signin` · [cases](port/accounts.md) · 1,433 lines

Settings' Agents tab. **Done.** It also answers `ServerAgents`, the last step of installing Dray (`add-server`), whose dialog draws it inside `with_heading`. Its accounts, form fields and calls to a server are `ui-signin`'s. Each machine is read and written on its own. Left: `agent_availability` is read here and by the store at once; `gh_install` repeats `ui_prs::cli_fix_command`.

Files: `components/settings/AccountsSettings.tsx` `components/settings/AcpAgents.tsx` `components/settings/AddAgentMenu.tsx` `components/settings/BotAutoMerge.tsx`

### assistants

`parts/assistants` · needs `settings-rows` · [cases](port/accounts.md) · 528 lines

The Dray account card and the assistants connected to it. **Done.** `settings` draws the card over its tabs, and the assistants as its MCP tab, which React has at the end of Servers. With none connected the tab shows the Connect dialog's controls.

Left: read the link off `app.machines.links`, which `account.rs` still reads itself; use `kit::Copied` with `App::copy`, `App::after`, and `Button::cancel` and `action` in place of its own; its Google mark is also in `sign-in`, and `initials` in `settings`.

Files: `components/settings/AccountCard.tsx` `components/settings/AssistantsSettings.tsx` `hooks/useAssistants.ts` `lib/assistants.ts`

### vault-settings

`parts/vault-settings` · needs `settings-rows` `vault` · [cases](port/secrets.md) · 780 lines

Settings' Vault tab. **Done.** It answers `SettingsTab("secrets")` and puts Add secret beside the title with `header_action`. The vault itself is `crates/vault`'s.

Files: `components/settings/SecretDialog.tsx` `components/settings/SecretsSettings.tsx`

### servers

`parts/servers` · needs `settings-rows` `machines` · [cases](port/servers.md) · 1,603 lines

Settings' Servers tab: rows, menus, updates, remote access, the pairing code. **Done.** The tab puts its filter and Add server beside the title with `header_action`. It asks `add-server` for its dialogs with `Action::Server`, and draws that part's Tailscale controls as places.

The rows are `app.machines.servers.list`, and `src/model.rs` holds only what the page asks of each server. This machine's dot has no yellow for a try under way: the link says up or down alone.

Files: `components/settings/ServersSettings.tsx`

### add-server

`parts/add-server` · needs `machines` · [cases](port/servers.md) · 555 lines

Adding a server: address, host key, setting one up, Tailscale. **Done**, against a stand-in for `accounts`. The tab opens each dialog with a `ServerAsk` and draws the Tailscale controls as `Place::Tailscale`. Left for others:

- `servers`: send `Add`, `Trust` and `SetUp` to open the dialogs, `Orgs` when the orgs move, `Leave` when the tab goes; take `PickTailscale` and `Link` (React's `linkWhenUp`).
- `accounts`: `ServerAgents` is the setup's last step. What it hands `header_lead` and `header_action` goes in the footer, and a lead, which is a form's way back, hides Done.

Files: `components/settings/ServerSetupDialog.tsx` `components/settings/TailscaleSetup.tsx` `lib/tailscale.ts`

### tracker-settings

`parts/tracker-settings` · needs `settings-rows` `issue-data` · [cases](port/issues.md) · 658 lines

Connecting Linear, GitHub, GitLab and plugins. **Done.** It answers `SettingsTab("integrations")` with its two lists only: `settings` draws that tab's other cards above them. The dialog goes up from `Action::ConnectTracker(id)`, on any page.

Two stand-ins to swap: `src/rows.rs` (the settings card and rows) for `settings-rows`; `src/market.rs`'s listings, install and remove for `plugin-market`, which must share them through a crate.

From `settings`: answer `Place::SettingsTab("integrations")`; it draws under "Open files with" and Browser.

Files: `components/trackers/ConnectDialog.tsx` `components/trackers/FirstTracker.tsx` `components/trackers/TrackerOffers.tsx` `components/trackers/TrackerSettings.tsx` `components/trackers/TrackerSwitch.tsx` `lib/trackerOffers.ts`

### sandboxes

`parts/sandboxes` · needs `settings-rows` `cloud` `signin` · [cases](port/sandboxes.md) · 2,091 lines

Settings' Sandboxes tab: accounts, keys, sign-ins. **Done**: `./snap sandboxes`. `sandbox-bases` draws `Place::SandboxSize` and `Place::SandboxBases` in each account's block, `plugin-market` draws `Place::PluginMarket` at the foot, and both hear or send `Action::SandboxChanged` and `Action::ConnectSandbox`. One stand-in to swap out: `stand_in/`, for `crates/signin`'s method form and update lines.

Files: `components/settings/SandboxesSettings.tsx`

### sandbox-bases

`parts/sandbox-bases` · needs `settings-rows` `cloud` · [cases](port/sandboxes.md) · 1,293 lines

A project's base: its setup, building it, the log. Also the lower half of `SandboxesSettings.tsx`. `CloudSettings`' own page is never mounted; only its shared pieces are needed. **Done.** `state::call` goes to the server holding the account's key, and Fix starts its task on this machine, naming that server. Draws `Place::SandboxSize` and `Place::SandboxBases` in each account's block, and `SettingsTab("sandboxes")` while a base's setup is open. Hears `Action::SandboxChanged` from the sign-ins. See it with `./snap sandbox-bases`.

Files: `components/settings/CloudSettings.tsx`

### cloud-bots

`parts/cloud-bots` · needs `settings-rows` `cloud` `signin` · [cases](port/sandboxes.md) · 798 lines

Settings' Dray Cloud tab: bots that live there. **Done**, on `app.cloud`. Nobody has tried a real checkout from here.

Left: no test has a reply land after the page has closed.

Files: `components/settings/CloudBotsIntro.tsx` `components/settings/CloudBotsSettings.tsx` `components/settings/CloudBotsSetup.tsx`

### plugin-market

`parts/plugin-market`, `crates/plugins` · needs `settings-rows` · [cases](port/sandboxes.md) · 398 lines

The marketplace for sandbox and tracker plugins. **Done.** The section answers `Place::PluginMarket`, which `sandboxes` draws at the foot of its tab; its Connect button is `Action::ConnectSandbox`. `ui-plugins` holds the listings, install and remove, the install count and every plugin's mark, for `tracker-settings` and `icons` too. What each server has installed is `app.cloud`'s. Waiting on others: `rows.rs` and the copied prompt give way to `settings-rows`.

Files: `components/settings/PluginMarket.tsx` `components/InstallCount.tsx` `lib/pluginMarket.ts`

### onboarding

`parts/onboarding` · needs `sign-in` `signin` · [cases](port/onboarding.md) · 1,387 lines

First launch: the welcome, agents, tools, a project. **Done**: the welcome, setup's cards, the music and its mute button (`Place::MuteButton`). `./snap onboarding` draws them.

What onboarding remembers is `ui_base::onboarding` (`state.ts`). `setup_due` and `bot_due` say which pages are owed, `finish` ends the bot's, `this_run` says What's New should wait, and `ask_to_open_dray_bot` leaves the last page's ask, which this part carries out. `first-run` draws its own `Place::Cover` while `bot_due`, under the gate, and sends `Action::Uncovered` when it ends.

Files: `components/onboarding/Onboarding.tsx` `components/onboarding/Welcome.tsx` `components/onboarding/agents.tsx` `components/onboarding/MuteButton.tsx` `components/onboarding/onboarding.css` `components/onboarding/state.ts` `components/onboarding/welcomeSounds.ts`

### first-run

`parts/first-run` · needs `onboarding` `bots` · [cases](port/onboarding.md) · 909 lines

First launch, the second half: a bot, importing sessions, a first task. **Done.** `./snap first-run` draws every step. It is a `Place::Cover` while `onboarding::bot_due`, never while the sign-in gate stands instead of the app, and everything in it moves on the frame's own clock (`tween.rs`), so a scene can stop at any moment.

Also here, in a release build alone:

- `cli.rs` installs the bundled `dray` at launch. It is a copy of the Tauri app's `cli.rs`, which the core keeps behind its `desktop` feature. `packaging` puts `dray-cli` beside the app's binary.

Files: `components/onboarding/BotSteps.tsx` `components/onboarding/FirstTask.tsx` `components/onboarding/ImportStep.tsx` `lib/readerName.ts`

### carry-settings

`crates/carry` · needs `first-run` · [cases](port/carry.md) · 0 lines

A reader who moves from today's app finds their settings as they left them. **Done**, tried on Linux and, from its LevelDB, Windows: macOS wants one launch before release. `ui_carry::over` runs once, before the app reads a preference, and [port/carry.md](port/carry.md) says what comes over, what stays and why.

- The names are React's, so a setting added there needs one line in `forms.rs`. A test reads `apps/desktop/src` and fails until it has one.
- Try it with a debug build: `DRAY_CARRY_FROM=<a home folder> ./scratch app`. A debug build carries nothing otherwise.

### packaging

`packaging/server` `packaging/updater` · needs `desktop` `updates` `carry-settings` · [cases](port/packaging.md) · 0 lines

The app as something to install: a `.deb` and an AppImage, a Mac `.app` and `.dmg`, Windows' installers, `part-server`, which keeps a server running for an installed app, and `part-updater`, which finds, checks and installs an update, back to the Tauri app included. All of it is in [packaging/](packaging/README.md), which also says how each is signed, how an update is swapped in and how a reader's Tauri install becomes this one. **Works on Linux x86_64**, where both packages are installed and opened by `packaging/linux/smoke.sh`. The Mac and Windows ones are written and were never run, nor was arm64.

A release build alone starts a server; a debug one attaches to whatever serves its `DRAY_HOME`, as before.

Left: publishing, which nothing here does. Its server still takes itself for a remote one in some things: [What it can't do yet](packaging/README.md#what-it-cant-do-yet).

## Not needed

| File | Why |
|---|---|
| `hooks/useHandlers.ts` | Keeps callbacks stable across React renders. Rune builds no closures between frames. |
| `lib/liveChunks.ts` | Splits a live reply so WebKit lays out less of it. Rune draws only what moved. |
| `lib/utils.ts` | `cn` joins class names. Its `MASKED_INPUT_TYPE` is `TextEdit`'s own password mode. |
| `components/files/FileTabs.tsx` | Only a demo page imports it. The app's file tabs are drawn by `ViewTabs.tsx` (tabs). |
| `lib/surveys.ts` | PostHog's web widget, dropped on purpose. |
| `vite-env.d.ts` | Vite's types. |
| `test/find.ts` | A React test helper. |
| `test/renderHook.ts` | A React test helper. |

## Off in the React app today

Don't build these unless the flag has moved: `CLOUD_TASKS`, `BOAT_STOP_WARNINGS`, `CREW_BESIDE`, `CloudSettings`' own page, and `LinkDialog`, which nothing opens.

## What is Rust in the Tauri app already

111 commands never reach the server: the app answers them itself, from `apps/desktop/src-tauri`. The table in [port/desktop.md](port/desktop.md) gives each one's file and the job that needs it. Most of that code is behind the core's `desktop` feature, which pulls in Tauri. Reusing it means moving it out, which edits `apps/desktop`, so ask before you start.
