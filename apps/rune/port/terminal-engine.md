# The terminal engine

`OC/` is `packages/desktop` in anomalyco/opencode, `RUNE/` is `crates` in anomalyco/rune, `DRAY/` is `apps/desktop`.

**What it gives.** A terminal emulator and its worker thread, no drawing. Bytes in, a `TerminalSnapshot` out: rows of 16-byte cells with colours, background runs, cursor, scroll position, links, title, folder and modes (`OC/crates/terminal/src/types.rs`). Also key, mouse and paste encoding, selection, find, scrollback, resize with reflow, and finished-command marks.

**Entry points** (`OC/crates/terminal/src/lib.rs`, `pty.rs`).

- `TerminalSession::spawn_stream(config, restore, waker) -> (TerminalSession, StreamHandle)`: **no OpenCode server needed**. `StreamHandle::feed(bytes)`, `exit(code)`
- `TerminalSession::spawn_persistent_pty(server, id, ..)`: OpenCode's `/api/pty` socket
- On a session: `snapshot`, `generation`, `send_key`, `send_mouse`, `paste`, `scroll`, `resize`, `select`, `selected_text`, `find`, `hyperlink_at`, `set_theme`, `drain_events`, `cursor_offset`
- `VtCore`: the same emulator with no thread

**Path crates pulled in.** `opencode-kit` 69,591 and `net-trust` 2,081. Native code uses them only in `pty.rs` (one import, `Server`) and `persistent_pty.rs`. Without the socket client, its state machine and the browser build, about **8,700 lines** remain, and they need only `rune-core`, `memchr` and, for the build script, `rune-sha`.

**How tied its look is.** Barely. `TerminalTheme` is plain data: foreground, background, cursor, selection strength, 16 colours (`src/theme.rs`). `themeFor` in `DRAY/src/lib/terminal.ts` already works out the same values. OpenCode's drawing is elsewhere, in `OC/features/terminal-surface` (16,096 lines, tied to its palette and host).

**Drawing it: `rune::grid`.** `RUNE/rune-el/src/el/grid.rs` (805 lines), exported as `rune::GridRow`, is made for this.

- `grid(cols, cell_w, cell_h, rows: Vec<Rc<GridRow>>)`, one element for the whole screen.
- A row is a line with styled spans, plus `cell` for wide characters, `fill` for backgrounds and selection, `shape` for box drawing and curly underlines, `link`, and `wraps`.
- Hand back the same `Rc` for an unchanged row and it is not shaped again. Ghostty's `TerminalRow` has a stable id and content hash, so the two fit.
- `grid_caret`, `grid_caret_color` and `ime_cursor` cover the cursor, screen readers and input methods.
- It needs Rune's `terminal-grid` feature, on by default.

**Its wire against Dray's.** They differ, and Dray's stays.

| | OpenCode (`src/persistent_pty.rs`, `connection.rs`) | Dray (`DRAY/docs/terminal.md`, `src-tauri/src/terminal.rs`, `serve.rs`) |
|---|---|---|
| Transport | One WebSocket per terminal, with a controller and observers | Events on the shared connection |
| Joining | `attached`, replay, `replay_complete` | `terminal_open` answers the raw tail and its `end` offset |
| Order | Order on the socket | `terminal_output` carries `start` and `end`; drop what is before `end`, refetch on a jump |
| Flow control | None seen in the state machine | `terminal_ack` every 128KB, 512KB window, `terminal_gap` |

**To work with our server.** This is the whole job:

1. **Let bytes out.** `run_stream_worker` throws away everything the emulator wants to send: encoded keys land in a `sink` vector that is cleared, and replies are dropped (`src/pty_worker.rs`). As it is, typing does nothing. Pass the bytes to a callback, and send them as `terminal_write`, one call at a time, as `terminal.ts` does. Small change, but nothing works without it.
2. **Port the offset rules** from `open` and `apply` in `DRAY/src/lib/terminal.ts` (15 tests to port): hold chunks during an open, drop old ones, refetch on a gap.
3. **Joining.** Pass the tail as `RestoreState { buffer, cursor: Some(end) }`. Restoring already discards replies, so replayed questions are not answered into a running shell.
4. **Acks.** `cursor_offset()` counts bytes taken by the worker from that start, so it can drive `terminal_ack`. It moves just before a chunk is parsed, not after, by up to 256KB.
5. **Refetch.** No reset is exposed on the session. Start a new session with the fresh tail, or feed `ESC c` first.
6. **Sleep.** Dropping the session after 20s off screen and calling `terminal_unwatch` matches React.
7. **Two sizes to keep.** Scrollback defaults to 10,000 lines; Dray's emulator keeps 2,000. Dray draws 12px Geist Mono at 1.2 line height (`DRAY/src/lib/terminalEngine.ts`).
8. **Bare URLs.** The core gives OSC 8 links only. OpenCode finds bare URLs in `OC/features/terminal-surface/src/links.rs`.

Two notes on Dray's docs: `docs/terminal.md` says the tail is 512KB, but `TAIL` in `terminal.rs` is 256KB; 512KB is the ack window.

**Build needs.** This is the real price. `libghostty-vt` is Zig, linked statically. `OC/crates/terminal/build.rs` looks, in order, for:

1. `GHOSTTY_VT_LIB=/path/to/libghostty-vt.a`: a ready library. **No Zig, no network.**
2. A machine cache, `~/.cache/seer/ghostty-vt/<key>/`, or `GHOSTTY_VT_CACHE_DIR`.
3. Otherwise it builds, downloading as it goes:
   - Ghostty source from `tip.files.ghostty.org` at commit `83fb95624b`, checked by SHA-256
   - Zig 0.17.0, unless `ZIG` or `PATH` has a 0.17: tried first from **17 community mirrors in random order**, `ziglang.org` last, checked by SHA-256 (`build_support.rs`)
   - Zig's own packages for Ghostty, fetched by `zig build`, plus `arocc` from GitHub

There is no download of a ready-made library in the code. The cold path needs `curl` and `tar`. Each `zig build` try is allowed 10 minutes. Their own comment records a release that failed on every platform when these downloads failed. Zig is not installed on this machine.

Targets covered: Mac, Linux (glibc 2.31 and musl) and Windows MSVC, each on x86-64 and Arm. Mac also links `c++`.

For us: build the library once per target in CI, keep the files with their hashes somewhere we control, and have the build script take only that, refusing to download anything else. Otherwise every agent sandbox builds Ghostty on its first compile.

**Test coverage.** None, over about 1,040 lines of hand-written C bindings (`src/ffi.rs`, `ffi/`, `ffi_fns.rs`). The bindings match one commit of Ghostty, which calls itself `1.4.0-main`, so the library and the bindings must always move together.

**Licence.** The crate: MIT, Anomaly. `libghostty-vt`: MIT, "Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors" (`OC/THIRD_PARTY_NOTICES.md`, line 1479). **One thing to settle:** the native build turns on `-Dsimd=true`, which links C++ code (the build script names highway). OpenCode's notices list Ghostty alone. Read the licences inside the Ghostty source archive before shipping. `-Dsimd=false`, as their browser build uses, leaves that C++ out and costs speed.

**Verdict: take pieces.** Rune has the grid and no emulator, and writing one is not sensible. The core has a clean stream entry, plain theme data and little to cut.

**The other choice, if Zig is unwelcome.** `vt100` 0.16 is already in our tree through the core (`apps/rune/Cargo.lock`), and the server uses it for `dray terminal read`. It is pure Rust and would show a screen today. I did not read its code; as I remember it does not reflow on resize or keep links, so check first. `alacritty_terminal` is the usual fuller pure-Rust option, also unread here. Put a small `Engine` trait in front, as `terminalEngine.ts` does, so either can start the part and Ghostty can replace it.

**Smallest useful piece.** In order:

1. `OC/crates/terminal/src/` without `persistent_pty*`, `wasm/`, `connection.rs` and the socket half of `inbox.rs`, plus `build.rs` cut down to the ready-library path.
2. `OC/features/terminal-surface/src/draw.rs` (371 lines): box drawing, blocks and underlines as Rune shapes. Imports only `rune` and `terminal`. Take it whole.
3. `grid/rows.rs` in the same place: turns a snapshot into `GridRow`s and reuses them. Its cache is tied to OpenCode's tabs, so copy the approach.
4. `input.rs` for the map from Rune keys to Ghostty keys, and `links.rs` for bare URLs. Both are mixed with OpenCode's host.
