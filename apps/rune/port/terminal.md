# terminal

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Shell tabs inside a session, running on the session's server; the app is a terminal emulator that attaches to them.

**Commands and events.** `terminal_open {sessionId,home,n,rows,cols}` answering `{data,end,exited}`, `terminal_write`, `terminal_resize`, `terminal_close`, `terminal_ack {end}`, `terminal_unwatch`. Events `terminal_output {terminal,start,end,data}`, `terminal_exit`, `terminal_started`, `terminal_closed`, `terminal_gap`. `terminal_events` (app) only sets up the Tauri channel; a native client reads them off its socket. Output goes only to connections that opened that terminal.

**Needs.** wire — theme (colours, font) — tabs (tab entries, closed-tab stack, + menu with machines and bot task submenu) — markdown (`lib/openLink`) — browser (opens links) — shell. Settings' sandbox sign-in reuses the pane.

**Cases to match.**
- Tabs "Terminal", "Terminal 2", taking the lowest free number per shell. Every pick opens a new tab. A server without `terminalTabs` gets one.
- Separate shells for the session, a machine's home (`terminal:home:<server>`) and a bot's task (`terminal:task:<session>`). Server id is `<session>[:home][#n]`.
- A tab an agent opens appears unselected. One closed elsewhere disappears. Settle and delete close them.
- A refused close is retried on reconnect, unless the tab was reopened.
- Reattach on reconnect. Bytes already in the snapshot are dropped by offset.
- A gap (`start > end`, or `terminal_gap`) refetches; output arriving during an attach is held.
- Acknowledge every 128 KiB or when caught up, or the server stops sending. The window is 512 KiB; the snapshot tail is 256 KiB.
- Writes go one at a time, batched.
- Keys wait for the attach, and on a fresh shell for first output plus 150ms (or 1.5s).
- Keys typed between picking the tab and focus are held (400ms timer, 1.5s expiry, ends on click or a key reaching the terminal). Only Enter, Backspace and printable keys.
- Focus moves to the terminal after the menu closes.
- Resize sends are debounced 80ms; fit on every pane resize.
- Exit prints a dim "[exited N]"; the next key starts a fresh shell, once. An attach error prints dim.
- Off screen for 20s: the emulator is dropped and `terminal_unwatch` sent; returning redraws from the snapshot.
- Cmd+W closes the tab. On Linux and Windows, Ctrl+W goes to the shell.
- Font Geist Mono 12px, line height 1.2, blinking cursor, 2000 lines of scrollback.
- Background is opaque: background plus frame plus sheet composited. Foreground is the text colour. ANSI colours are One Dark and One Light (lists `DARK`/`LIGHT` in `lib/terminal.ts`); selection `#ffffff33` / `#00000026`. A theme change recolours live.
- Links (OSC 8 and bare URLs, including wrapped ones) on primary click: session browser; ⌘/Ctrl-click the system browser. A localhost link is forwarded from the terminal's machine.
- The sign-in variant (`outside`) sends every link to the system browser.
- Pane: bottom corners radius 8, padding 12px by 8px. Only the selected tab mounts an emulator. No tabs left returns to chat.

**Snapshots.**
- `terminal-ansi-dark` and `terminal-ansi-light`: all 16 colours.
- `terminal-exited`.
- `terminal-wrapped-link-hover`.
- `terminal-tabs`: three numbered tabs.
- `terminal-attach-error`.

**Hard in a native toolkit.** The VT emulator and cell renderer, IME, selection, copy and paste, links. Do not write it: OpenCode's `packages/desktop/crates/terminal` (MIT) is an embeddable Rune pane over libghostty-vt. It speaks OpenCode's `/api/pty` WebSocket, so its transport must be swapped for the commands above, and its build fetches or builds libghostty-vt. It was read only as far as its README and Cargo.toml.
