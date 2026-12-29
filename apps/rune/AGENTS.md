# Working on the Rune app

Dray's desktop app, drawn natively by [Rune](https://github.com/anomalyco/rune). It must look and act exactly like the React app in `apps/desktop`. A debug build owns no server: it attaches to a running `dray-serve`, as the phones do. An installed one keeps its own ([packaging](packaging/README.md#the-server)).

You were given one job from [PARTS.md](PARTS.md). Read that section, its notes in `port/`, then this file.

## Layout

```
app/        the binary: a list of parts, one line each
crates/     what parts share. base (the App, places, keys), store, wire, theme, kit, icons…
parts/      one screen or behaviour each: src/, examples/snap-<part>.rs, fixtures/
port/       what the React app does, screen by screen
patches/    our fixes to Rune, applied as it builds
```

- **A part depends on `crates/*`, never on another part.** Two parts meet at a `Place` or an `Action` ([part.rs](crates/base/src/part.rs)).
- **A part is a unit struct implementing `Part`.** It answers `draw(place, app)` for the places that are its own, and may take events, keys and actions.
- **What it remembers** is a struct of its own, `Default`, held by `app.part_mut::<Mine>()` and read by `app.part::<Mine>()`.
- **`draw` does no I/O and changes nothing.** It runs on every redraw. Ask the server from a handler with `app.call(cmd, args, |app, reply, tx| …)` and the same camelCase arguments as React's `invoke`.
- **Where React calls `trackFeature`, `trackSignInGate` or `trackOnboarding`**, act `Action::Report(…)`.
- **What the machine does** goes through three more methods: `window` (menus, focus, close), `frame` (before each frame: a clock, and where to act on what changed) and `answer` (a command the server never sees, as Tauri's own). `desktop` uses all three.
- **Menus and dialogs** go up with `app.float(…)` while drawing. One menu is open at a time: `app.open_menu(id, at)`.

## Adding a part

Every job already has its crate, registered. To add one more: copy a small part's folder, name it `part-<name>`, add one line each to the root `Cargo.toml`, `app/Cargo.toml` and `PARTS` in `app/src/parts.rs`, and a section to PARTS.md.

Stay in your own folder. If you need a change in a shared crate, keep it small and additive, put it in its own commit and say so in the PR: another agent may be in there too. A new `Place` or `Action` is one variant, added at the end of its group.

## Matching the React app

The React code is the spec, down to the pixel, the word and the millisecond.

1. **Read the component before drawing it.** Take sizes from its Tailwind classes (1 unit is 4px), colours from the token it names, words from its strings. Don't work from a screenshot alone.
2. **Colours come from `app.look()`**: `look.c.<token>` or `look.var("--name")`. Never a literal, unless React has one. Check every palette and both modes: `DRAY_UI_THEME=gruvbox DRAY_UI_MODE=light ./snap <part>`.
3. **Type comes from `ui_theme::type_`**, corners from `radius`, controls from `ui_kit`. If a control isn't there, add it to the kit rather than to your part.
4. **Every state counts**: empty, loading, failed, offline, very long text, one item, hundreds. The notes list them.
5. **No Rune or OpenCode look.** Their libraries are welcome; their defaults are not.
6. **Port the tests** beside the React logic you port, case for case.
7. **Don't invent.** No new feature, shortcut or wording. If React has a bug, copy it and say so.

The libraries to use, and those not to, are in PARTS.md under *Libraries*. `apps/desktop/DESIGN.md` and the matching file in `apps/desktop/docs/` hold the rules behind the look.

## Seeing it

**One part, no window, no server** (a second or two after an edit):

```bash
./snap sidebar                 # every scene, to out/sidebar/<scene>.png
./snap sidebar menu            # one
./snap sidebar menu --script clicks.json --at 0.5   # Rune's own flags: --tree, --strip, --video…
```

A scene is a name and a function that puts the app in a state, in `examples/snap-<part>.rs`. `fixture::world(app)` gives sessions, a bot and transcripts; `app.answers(&[("list_projects", json!([…]))])` answers calls. Keep a job's own data in its `fixtures/`. Look at the PNG yourself.

**The whole app on a server of your own**:

```bash
./scratch start                # builds dray-serve, starts it on ~/.dray-rune, seeds it
./scratch app
./scratch stop
```

Never point it at `~/.dray`: that is this machine's real server, and maybe the one running you. Stop only what you started, by process id. Agents you start for a test run Claude Code on Haiku at low effort.

**Beside React.** The React app runs in a plain browser on the same scratch server, so both draw the same sessions:

```bash
./scratch react                # prints the address
dray browser set viewport 1200 800
dray browser open "<address>"
dray browser screenshot        # prints a PNG's path
./snap-compare out/sidebar/live.png <that path> --crop 240:800:0:0
```

Look at `out/compare.png`: ours left, React's right. A browser has no Tauri, so app-only things (glass, the browser, dictation) need the real app: `pnpm tauri dev` in `apps/desktop`. For one component in an odd state, `apps/desktop/demo/README.md` lists pages that already mount it.

## Before you hand over

```bash
cargo test --workspace             # not -p: see "The first build is long"
cargo clippy --workspace --all-targets
cargo fmt                          # never --all: it rewrites apps/desktop too
node scripts/parts.mjs             # if you moved a file between jobs
cargo build --workspace            # the whole app still builds
```

Then search the other `rune` PRs' "Needs" for your job's name, and cover what they ask of you. Needs for a job already merged go to the integrators.

```bash
gh pr list --label rune --state all --limit 100 --json number,title,body
```

Check your diff against the review rules, @REVIEW.md: each is a mistake made here before.

Update your section of PARTS.md, then open the PR, with the label from the start:

```bash
gh pr create --draft --label rune --base worktree-ivory-topaz-lagoon
```

The `rune` label keeps Greptile off it, on purpose; Claude reviews it instead. A PR without the label is Greptile's, which gets the same rules and Rune's source from [.greptile](.greptile/config.json). In the PR, put your snapshots beside React's, and list every case from the notes you did not do.

## Rune

- **Its API is searchable** in a clone at our commit: `docs/api-index.md`, then `crates/rune/README.md` and `ARCHITECTURE.md`. Your memory of it is probably wrong; it changes daily.
- **State changes in handlers, never in `draw`.** A handler gets `(&mut App, &mut Tx)`.
- **A long list** is `virtual_rows` on an element with `.growth(…)`, alone inside a separate `.scroll(…)` parent. No growth, or other children beside the rows, panics; scroll on the same element builds every row.
- **Costly rows** go behind `rune::memo(key, version, build)`. The version must cover everything the row reads, `look.version()` included.
- **Nothing moves unless you say so.** Rune eases every change by default; the window lands them all at once, and going to another task, tab, page or project ends what still runs. For something React does animate, say `.animated_changes()` and give it React's own curve, or wrap what moves whole (a menu, a dialog) in `ui_kit::moves`. `app/src/switches.rs` holds every switch to one frame.
- **A size that decides what is drawn** is read with `ui_base::laid_width(key)` as you draw, so the first frame is right. Kept from `on_layout`, it is a frame late. In a list's rows, read it only where it counts: each row that comes in view draws the window again.
- **Sibling keys must differ**, or Rune renames one and its state moves.
- **Rune's pins move together**, `rune-markdown`'s included, by one person, in a PR of its own. Never bump one for your job. Our fixes to Rune go with them: [patches/rune-window](patches/rune-window/README.md) and [patches/rune-runtime](patches/rune-runtime/README.md) say how.
- **What moves for long must not walk the window.** `.live_scale`, a mask on a loop, a `Sequence` that turns or moves, and a shape whose number of pieces changes all have Rune go over every element for each frame. Draw it in a `canvas_with_live` or a `Pixels` of a fixed size on `ui_faces`' clock, as `crates/faces` does; a light over words is `ui_kit::shimmer`. `crates/kit/tests/marks.rs` holds loops to it.
- **What must happen as the app ends** goes in `Part::quit`. Never `on_quit` in `Part::window`: Rune keeps only one, and yours would take every other part's away.
- **Building on Linux needs `libasound2-dev`**, for dictation's `cpal`: `sudo apt install libasound2-dev`.
- **The first build is long** (about 10 minutes, 900MB of git), and the terminal's emulator adds 5 to 25 once per machine: it fetches Zig and Ghostty's source and keeps the result in `~/.cache/seer/ghostty-vt`. `GHOSTTY_VT_LIB` names a library already built. After that a part rebuilds in a second or two.
- **Build and test with `--workspace`, not `-p`.** Picking crates changes the features Rune is built with, so nearly every round rebuilds it, which takes minutes and fills the disk with copies.

## Style

Comment only what the code can't say: why, never what. A `///` line on every `pub fn`. Short, plain words. Code taken from OpenCode or Rune keeps its notice, in `THIRD-PARTY-LICENSES.md`.
