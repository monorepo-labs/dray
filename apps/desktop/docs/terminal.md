# Terminal

A tab kind beside Browser, Diff and Files (#1988). A task's + menu offers one
Terminal, and so does the new-tab page's cards; the New task page's + offers a
Terminal submenu of machines.

## Where the shell runs

**On the server, never in the window.** [terminal.rs](../src-tauri/src/terminal.rs)
holds each shell in a PTY on the machine the session runs on, so a remote,
Boat or Cloud task's terminal runs there, and a hidden tab, a session switch
or a reconnect leaves it running. Closing the tab ends it (`terminal_close`),
and so does settling or deleting its session.

Two kinds, keyed on the server by a row id:

- **A task's terminal**, `<session>`: its own folder, its worktree or
  checkout, on the machine the task runs on. One per task, and the task's +
  offers nothing else — no home folder, and nothing on this desktop for a
  task on another machine (Yogesh's call). A deleted worktree falls back to
  home.
- **A home terminal**, `new-task:home`: the New task page's tab strip, its +
  listing this computer and each connected server; one per machine, at its
  home folder. "Root directory" in the request meant this.

The shell is the user's login shell (`CommandBuilder::new_default_prog`), with
`DRAY_SESSION_ID` set so `dray` typed there acts on that session.

## The wire

`terminal_open` starts or joins the shell and answers the raw tail (512KB) to
replay; `terminal_output` events carry `start`, the byte offset of their first
byte. The snapshot and every event are made under one lock, so a client drops
an event whose `start` is before the snapshot's `end` and never sees a gap or
a repeat, whichever order the reply and the events arrive in. A UTF-8
character split across two reads is held back until it completes.

**Output reaches only the connections that opened that terminal.** The hub
keeps `terminal_output` off its general event stream (`Hub::terminals`), and a
connection forwards the ids its own `terminal_open` named. Broadcast whole, a
`seq` flood in one terminal held every client's webview at 100% CPU throwing
it away, and could push a client past `EVENT_BACKLOG`, which drops it. A
client that falls behind a flood skips ahead instead; the jump in `start`
makes it fetch the screen again.

**A connection runs at most 512KB ahead of its emulator** (`TERMINAL_WINDOW`).
The client acks what xterm has parsed (`terminal_ack`, every 128KB and on
catching up); past the window the server skips, and **sends `terminal_gap`
with the first chunk it skips**, never waiting for an ack: a client that has
acked all it was sent acks nothing more, so a gap held for its next ack froze
the screen for good after a burst, two bursts in five on a Mac. The client
refetches the screen on a gap, and one that lands while a refetch is out
refetches again after it, since that one may have read the screen before the
hole. Chunks that arrive during a refetch are held and applied after. Unchecked, a
`yes` burst queued faster than WebKit drew it, and WebContent grew by 340MB
on a Mac. WebKit keeps what a burst made it allocate and gives it back
slowly, closed tab or not; the window keeps that a one-off high-water mark
rather than something every burst adds to.

**Output goes out at most every 5ms per terminal** (`COALESCE`). An idle
terminal's echo goes at once; under a flood reads gather, 122 events for
17MB where it had been 31,000.

Keystrokes go out one `terminal_write` at a time, batched while one is in
flight ([terminal.ts](../src/lib/terminal.ts)): two writes in flight can
overtake each other on the wire. Keys typed while the shell is still
starting wait for the attach, or they reach a server with no shell.

## What it costs

Measured on the Linux box, release `dray-serve`, a debug app:

- Server: ~0.3MB per terminal plus the shell (~6MB for bash). A terminal that
  has scrolled through 17MB holds ~7MB more: the 512KB tail and 1000 lines of
  `vt100` cells for the agent (`SCROLLBACK`).
- Webview: the first terminal ~128MB on a fresh page (xterm and a WebGL
  context, drawn in software on a box with no GPU), ~30MB later on; a further
  one ~7MB while hidden. The emulator keeps 2000 lines of scrollback.
- Keystroke echo: 0.26ms median through the server; 3ms to reach the page and
  8ms to the next drawn frame in the app (p95 7ms and 18ms).
- Output: 24–27MB/s through the server. A 17MB `seq` floods the webview at
  ~400% CPU in software GL, and the rest of the app stays responsive.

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

**Picking a terminal claims the keyboard until its pane has focus**
(`claimKeys`). The view takes a render to switch, and in that gap the chat
composer's type-to-focus took the first keys, so a command's first word
landed in the chat and the terminal looked deaf. Held keys go to the
terminal in order; the claim ends on the first key that reaches xterm itself,
on any click, or after 1.5s.

**A terminal hidden 20s gives up its WebGL renderer** (`setVisible`,
`HIDDEN_GRACE`): each context and glyph atlas cost ~30MB. Not at once: made
again on every show, the renderer leaked ~22MB of WebKit graphics memory per
show on a Mac, so a glance at the chat and back keeps the one it has. Dropped,
its context is lost explicitly (`WEBGL_lose_context`) rather than left to the
collector. Each chunk carries its `end` offset, so the client counts bytes
without copying the data.

**Keys wait for a fresh shell's first output.** Sent sooner, the tty echoed
them above the prompt and the shell drew them again after it.

## The agent's side

`dray terminal read|run|type|press|wait`, the task's own terminal only. Every
verb opens the terminal where none runs, and the app puts its tab up unlit
(`terminal_started`). `read` is a `vt100` screen model kept beside the tail,
so it answers what the user sees; `run` types the command and Enter, then
answers the output once it has gone quiet for 800ms, 30s at most. The base
prompt of every harness names it.

Not built: phones, splits, a terminal list that survives a page reload.
