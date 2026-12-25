# Terminal

A tab kind beside Browser, Diff and Files (#1988). A task's + menu offers
Terminal, with a submenu of machines where it reaches more than its own, and
so does the new-tab page's cards; the New task page's + offers a Terminal
submenu of machines. **Every pick opens a new tab**, never the one already
there: "Terminal", then "Terminal 2" and so on.

## Where the shell runs

**On the server, never in the window.** [terminal.rs](../src-tauri/src/terminal.rs)
holds each shell in a PTY on the machine the session runs on, so a remote,
Boat or Cloud task's terminal runs there, and a hidden tab, a session switch
or a reconnect leaves it running. Closing the tab ends it (`terminal_close`),
and so does settling or deleting its session.

Two kinds, keyed on the server by a row id:

- **A task's terminal**, `<session>`: its own folder, its worktree or
  checkout, on the machine the task runs on. A deleted worktree falls back to
  home.
- **A home terminal**, `<row>:home`: at a machine's home folder. The New task
  page's tab strip holds these (`new-task:home`), its + listing this computer
  and each connected server; a task's + opens one on any machine other than
  its own. "Root directory" in the request meant this.

**A bot's row offers a terminal for each of its open task tabs** (#2291). The
row is the bot chat's, so its + once built every tab for that chat: the bot's
folder on the bot's server, even with a task lit whose machine the app only
follows through it. Now + → Terminal's submenu lists, beside the bot's own
machine and the others, each task tab open in the row by its face, title and
machine, whichever tab is in front; a pick opens a new shell in that
task's folder on its machine, however many it already has. The tab carries
`session`, the task, and every call for it names that session on the task's
server (`shellOf`); its key is `terminal:task:<session>`, numbered after the
task's shells in any row. Such a tab is the task's shell, so the bot chat
settling only drops it, and the task's `terminal_closed` or settle drops it
from the bot's row.

**Each is numbered per row, kind and machine**, `n`, and its tab is named by
it: `n` 1 is "Terminal", 2 is "Terminal 2". The server keys the first as it
did when a row held one, `<session>`, and the rest `<session>#<n>`
(`terminal.rs`'s `key`), so a client or server from before numbering still
reaches the first; every command takes `n`, 1 where absent. A new tab takes
the lowest number its row leaves free, on the client for a pick and on the
server for an agent, so the two agree; the client cannot see a shell its tabs
lost to a page reload, and picking Terminal then joins that number's shell.
`terminal_started` and `terminal_closed` carry `sessionId`, `home` and `n`.

**A server says it numbers terminals** (`terminal_tabs` in its welcome,
`ServerInfo.terminalTabs`). One from before ignores `n`, so a second tab
there joined the first one's shell and closing it ended both; on such a
server a pick lights the one tab it has, as before. This computer's server is
always the app's own build, so it is never asked.

The shell is the user's login shell (`CommandBuilder::new_default_prog`), with
`DRAY_SESSION_ID` set so `dray` typed there acts on that session.

**On Windows the server answers the ConPTY's first question itself.** It asks
where the cursor is (`ESC[6n`) and runs no shell until it hears. xterm would
answer, but a tab an agent opens goes up unlit with no emulator, so `dray
terminal run` there got nothing back. The query is answered as it is read and
kept out of the tail and the events: a tab opened later would answer the one
in its replay too, into a shell already running.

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
hole. Chunks that arrive during a refetch are held and applied after. Each
chunk carries its `end` offset, so the client counts bytes without copying the
data. Unchecked, a
`yes` burst queued faster than WebKit drew it, and WebContent grew by 340MB
on a Mac. WebKit keeps what a burst made it allocate and gives it back
slowly, closed tab or not; the window keeps that a one-off high-water mark
rather than something every burst adds to.

**Terminal events reach the page on a channel of their own** (servers.rs's
`TERMINAL_EVENTS`, `terminal_events`), never `server_event`. Tauri delivers
an event as a script the webview evaluates with the payload inside it, so a
flood's 32KB chunks ran through WebKit as hundreds of scripts; a `Channel`
hands one over 8KB over the IPC protocol as a response body.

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
- Webview: the first terminal ~90MB on a fresh page (xterm and a WebGL
  context, drawn in software on a box with no GPU), 10–40MB later on, and
  nothing once asleep. A 16MB flood through a visible one leaves next to
  nothing behind; on the event path it left ~100MB. Five opened, flooded and
  closed three times over, WebKit settled 15–20MB higher each time, every
  emulator collected. The emulator keeps 2000 lines of scrollback.
- Keystroke echo: 0.26ms median through the server; 3ms to reach the page and
  8ms to the next drawn frame in the app (p95 7ms and 18ms).
- Output: 24–27MB/s through the server. A 17MB `seq` floods the webview at
  ~400% CPU in software GL, and the rest of the app stays responsive.

## The emulator

xterm.js with the WebGL, fit and web-links add-ons, named in
[terminalEngine.ts](../src/lib/terminalEngine.ts) alone, so ghostty-web
(xterm.js's API over Ghostty) swaps in there. One emulator per terminal lives
in a module map and is moved into the pane on mount, so switching tabs keeps
its scrollback and selection without a replay, until it sleeps (below). A page reload loses the tabs,
as it does every titlebar tab; reopening one joins the running shell.

**Its background is the sheet's colour, computed, never transparent**: WebGL
draws a transparent grid black on WebKitGTK. `themeFor` lays
`--background`, `--surface-frame` and `--surface-sheet` on a canvas the way
the page lays them, and the pane wears the same colour so its padding draws
no seam. Under real vibrancy on a Mac this can differ by a shade.

**A link opens through `openLink`, as a transcript's does** (#2279): a
click lands in the session's browser, ⌘-click (Ctrl elsewhere) in the system
one. Both kinds go there: OSC 8 hyperlinks a CLI prints around its text
(`linkHandler`), and bare URLs read off the screen, a soft-wrapped one joined
across its rows (the web-links add-on). xterm's own OSC 8 handler asked
`confirm()` and then called `window.open`, which a webview drops. A loopback
link is forwarded off the terminal's own machine (`from`), not the selected
session's, since a task's + opens terminals on others. Only a primary click
opens one: xterm activates on any button's mouseup. Settings' sandbox sign-in
terminal sends every link to the system browser (`outside`), as no session's
browser is on screen there.

**Cmd+W closes the terminal tab on screen**, the New task page's included.
On Linux and Windows Ctrl+W inside the terminal is the shell's delete-word,
as in any terminal app, so the chord closes the tab only from outside it. xterm keeps every plain
Ctrl+letter that way, Linux's Ctrl+Q for Quit included (#2708): a shell and
vim both mean something by it. Ctrl+Shift chords do reach Dray.

**Opening one from the + menu keeps focus in it** (`onCloseAutoFocus`). Handed
back to +, the reader's first space reopened the menu and Enter picked Diff.

**Picking a terminal claims the keyboard until its pane has focus**
(`claimKeys`). The view takes a render to switch, and in that gap the chat
composer's type-to-focus took the first keys, so a command's first word
landed in the chat and the terminal looked deaf. Held keys go to the
terminal in order; the claim ends on the first key that reaches xterm itself,
on any click, or after 1.5s.

**A terminal off screen 20s sleeps** (`SLEEP_AFTER`, `rest`/`wake`): its
emulator is disposed whole — screen, scrollback, WebGL renderer — and
`terminal_unwatch` stops the server sending it; the shell runs on. Showing it
again builds a fresh emulator from the server's snapshot. A live emulator cost
60–80MB a terminal on a Mac and a flood through it more, and WebKit gave
little of that back while the emulator lived. Not at once: a glance at the chat
and back keeps the one it has, as a renderer made again on every show cost
~22MB of graphics memory each time. Disposed, its WebGL context is lost
explicitly (`WEBGL_lose_context`) rather than left to the collector.

**An emulator is blurred before it is disposed.** Disposed with focus in its
textarea — Cmd+W from inside it, or a tab hidden and put to sleep — xterm
kept a render callback scheduled that held the whole terminal, buffers
included, for the life of the page: removing a focused element fires no
`blur`, so xterm never learned it had lost focus. Found with a heap snapshot
over WebKit's remote inspector (`WEBKIT_INSPECTOR_HTTP_SERVER`): the path ran
from a GC root through `RenderDebouncer` to the `Terminal`.

**Keys wait for a fresh shell's first output.** Sent sooner, the tty echoed
them above the prompt and the shell drew them again after it.

## The agent's side

`dray terminal read|run|type|press|wait|list`, the task's own terminals, and
the tabs the reader opened in its row on other machines (below).

**Without `--tab` a verb takes the first idle terminal, or opens a new one**
(`pick`): typed into a busy one, the command lands in the reader's dev server
as input, or its Ctrl-C stops it. Idle is the shell in front of its own tty:
on Unix the PTY's foreground process group (`tcgetpgrp`) is the shell's pid
while it sits at its prompt and the job's once it runs one, so a job sent to
the background with `&` leaves the terminal idle. A ConPTY has no foreground
group, so on Windows anything the shell started counts as busy. A shell that
exited is idle, since using it starts a fresh one. **A step that types claims
its terminal** until 2s after it ends (`Claim`, `CLAIM_GRACE`), and an
unnamed step skips a claimed one: two at once otherwise picked one idle shell,
and a job just typed reads as idle until the shell has forked it. The pick,
any new shell and the claim happen under one `TERMS` lock, so two steps never
take one free number either. `read` with no tab reads
the terminal the others would pick, so `read`, `wait` or `press` on something
the agent started earlier names its tab.

**`--tab "Terminal 2"` names one, busy or not**: to read a dev server's log or
press Ctrl-C in it on purpose. A name no tab holds is an error listing the
tabs. Every answer carries the tab it used (`Response::Terminal.tab`), which
the CLI prints on stderr as `[Terminal 2]`, and a `run` that outlives its
timeout names its tab in the hint. `--tab` and `list` ride protocol v45: an
older server ignores the tab and acts on its one terminal, which answers like
success. `list` prints each tab, idle or `busy: <program>`.

The app puts a tab an agent opened up unlit (`terminal_started`). `read` is a
`vt100` screen model kept beside the tail, so it answers what the user sees;
`run` types the command and Enter, then answers the output once it has gone
quiet for 800ms, 30s at most. The base prompt of every harness names it.

**Quiet counts only past the command's echo, and there can be two** (#2482,
`answers`). Typed before the shell is at its prompt, as in any new terminal,
the line is echoed by the tty and drawn once more after the prompt. That second
echo read as output, so a command quiet for 800ms before printing answered
without it.

**A tab in the row on another machine is reached through that machine**
(#2348). Picked from + on a bot's or task's row, it is a home terminal there,
keyed on this session (`<session>:home`), and that server holds no such
session, so it answered "no session". Now `list` on the session's own server
asks every machine on its list (`machines.rs`, the ones `--machine` names,
bar Cloud and sandbox task machines) at once and adds their tabs as
"Terminal on mac", by this server's name for the machine; `--tab "Terminal on
mac"` sends the step straight there (`elsewhere::terminal_step`), and the
answer's tab and a `run`'s hint come back named the same way. The far server
answers a session its index lacks from the home tabs keyed on it, and only by
name: an unnamed step there would open a shell no tab shows. A machine the
session's server does not list cannot be reached this way, as with
`--machine`. A machine on the list that is turned off or does not answer is
named under the list with why, so a tab missing there never reads as none. An unnamed
step stays on the session's own machine.

Settling or deleting a session ends every terminal it has on its own server
(`close_session`), and the app ends the ones on other machines
(`closeElsewhere`), which that server's settle never reaches.

Not built: phones, splits, a terminal list that survives a page reload.
