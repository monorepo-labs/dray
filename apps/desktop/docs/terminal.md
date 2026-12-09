# Terminal

A tab kind beside Browser, Diff and Files (#1988). The + menu and the new-tab
page's cards open one.

## Where the shell runs

**On the server, never in the window.** [terminal.rs](../src-tauri/src/terminal.rs)
holds each shell in a PTY on the machine the session runs on, so a remote,
Boat or Cloud task's terminal runs there, and a hidden tab, a session switch
or a reconnect leaves it running. Closing the tab ends it (`terminal_close`),
and so does settling or deleting its session.

Each session has at most two per server, keyed `<session>` and
`<session>:home`:

- **Terminal**: the session's own directory, its worktree or checkout. A
  deleted worktree or an unknown session falls back to home.
- **Home**: the server's home directory. "Root directory" in the request
  meant this. A task on another machine offers two: this desktop's home
  (the `local` server) and that machine's.

The shell is the user's login shell (`CommandBuilder::new_default_prog`), with
`DRAY_SESSION_ID` set so `dray` typed there acts on that session.

## The wire

`terminal_open` starts or joins the shell and answers the raw tail (512KB) to
replay; `terminal_output` events carry `start`, the byte offset of their first
byte. The snapshot and every event are made under one lock, so a client drops
an event whose `start` is before the snapshot's `end` and never sees a gap or
a repeat, whichever order the reply and the events arrive in. A UTF-8
character split across two reads is held back until it completes.

Keystrokes go out one `terminal_write` at a time, batched while one is in
flight ([terminal.ts](../src/lib/terminal.ts)): two writes in flight can
overtake each other on the wire.

## The emulator

xterm.js with the WebGL and fit add-ons, named in
[terminalEngine.ts](../src/lib/terminalEngine.ts) alone, so ghostty-web
(xterm.js's API over Ghostty) swaps in there. One emulator per terminal lives
in a module map and is moved into the pane on mount, so switching tabs keeps
its scrollback and selection without a replay. A page reload loses the tabs,
as it does every titlebar tab; reopening one joins the running shell.

**Its background is the sheet's colour, computed, never transparent**: WebGL
draws a transparent grid black on WebKitGTK. `themeFor` lays
`--background`, `--surface-frame` and `--surface-sheet` on a canvas the way
the page lays them, and the pane wears the same colour so its padding draws
no seam. Under real vibrancy on a Mac this can differ by a shade.

**Opening one from the + menu keeps focus in it** (`onCloseAutoFocus`). Handed
back to +, the reader's first space reopened the menu and Enter picked Diff.

## The agent's side

`dray terminal read|run|type|press|wait`, `--home` for the home one. Every
verb opens the terminal where none runs, and the app puts its tab up unlit
(`terminal_started`). `read` is a `vt100` screen model kept beside the tail,
so it answers what the user sees; `run` types the command and Enter, then
answers the output once it has gone quiet for 800ms, 30s at most. The base
prompt of every harness names it.

Not built: phones, splits, a terminal list that survives a page reload.
