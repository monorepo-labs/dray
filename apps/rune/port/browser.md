# browser

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The in-app browser pane: toolbar, start page, profiles, device sizes, and the page itself, drawn by an embedded Chromium that agents also drive with `dray browser`.

**Commands and events.**
- App-only: every `browser_*` and `chromium_*` command in the table above (app), and `forward_port` (app).
- Server: `list_local_servers`, `share_port`, `share_ready`, `stop_share`, `track_feature`.
- Events (from the app): `browser_tabs{sessionId,tabs}`, `browser_pick`, `cef_key{key,code,shift,alt,ctrl,accel?}`, `browser_shooting{sessionId,shooting,shot,tab?}`, `browser_driven{run,tab,verb}`, `browser_recording{sessionId,tab}`, `browser_profiles`, `chromium_status`.
- The app's hello to its local server carries `host:{browser}`. The server then sends `{"call":n}` frames for `dray browser` steps and expects `{"reply":n}`; with the app closed it uses headless Chromium.

**Needs.**
- tabs: `ViewTabs` draws browser tabs, order, split panes.
- kit: menus, tooltips, confirm, inputs.
- faces: `Orb` on a driven tab, avatars for profiles.
- icons: favicon fallback.
- wire: remote servers, port forward.
- markdown: link clicks open here (`lib/openLink`).
- settings: hosts `BrowserSettings`; spaces.
- terminal, changes, files: start page cards open them.
- transcript/composer: "ask the agent to restart" sends a prompt.

**Cases to match.**
- Toolbar 36px, bottom border: Back, Forward (disabled by state), Reload or Stop (Shift reloads hard), URL field (28px mono, "Search or enter a URL"), profile and device menus, DevTools, open in system browser, close pane.
- URL field: focus selects all; blur restores the page address; a new tab keeps its own draft; history suggestions with up, down, Escape; open suggestions hide the page.
- URL rules: a scheme is kept; loopback, IPv4 and `[::1]` get `http`; a space or no dot searches Google; else `https`.
- Load bar 2px gradient: creeps to 90% over 10s, finishes in 200ms, fades over 300ms after 200ms.
- Toolbar takes the page's background colour; luminance under 140 gives white ink.
- Open error shows as a red line.
- Favicon 14px; app mark for empty, `data:,` or broken. A driven tab shows an 18px orb, a line along the tab edge and "Agent is <verb>…" tooltip after 700ms; held 8s after the last step, 60s cap while running.
- Tab right-click: "Duplicate tab".
- Blank tabs create no browser until given a URL. Parked tabs load when picked. A closed pane shows "This page was closed." Cmd+Shift+T reopens.
- Tabs unseen for 30 minutes are discarded (not the agent's current one). Rune's sleep sooner: [browser.md](../../desktop/docs/browser.md).
- Device sizes: Default, Responsive, iPhone SE 375x667, iPhone 15 393x852, Pixel 8 412x915, iPad Mini 768x1024, iPad Air 820x1180, Laptop 1280x800, Desktop 1440x900, MacBook Pro 14 and 16, 1080p, 4K, then saved ones (`ade.browserDevices`). Clamped 200 to 4000.
- A fixed size centres and clamps to the stage; never scaled. 32px bar with name, size, rotate, delete (confirm), close; save form with width, height, name.
- Start page: Diff, Files and Terminal cards; local server cards (port, process, "this session"); "Recently visited" (8); hint "Search or enter a URL above, or open a link from the chat."
- Server list polls every 5s only while the pane is active and the window focused; no overlapping reads; a failed read keeps the last list.
- Share button expands to "Get shareable link"; then "Getting a certificate…", "Creating link…"; the link row has Cmd-click to system browser, copy, stop.
- Chromium not ready replaces the pane: "Downloading Chromium for the browser… N%" (floored), "Unpacking Chromium…", failure text with "Retry", "Chromium isn't downloaded, so the browser is off." with "Download Chromium"; 4px bar.
- Stopped server page (loopback http, connection refused; forwarded also empty response, closed, reset): "Nothing is answering on localhost:PORT", which task and machine, "stopped N min ago", ask-to-restart (then "Asked"), Retry, running list below; reloads once by itself when the server returns.
- Remote loopback URLs are forwarded and shown under their original address.
- Profiles: shared `default` and per-task `task`; pick beats space beats setting; a deleted pick counts as none. Settings: "New fresh profile per task", list, "New profile" with "Copy from", rename, delete (shared cannot be deleted). Renders nothing without a browser.
- Recording: an 80% veil with a blinking red dot, m:ss, "Recording in progress", "Live view is paused until recording stops."
- Keys pressed in the page come back as `cef_key` and must run app shortcuts (Cmd on Mac, Ctrl elsewhere).
- Trap today: the page is a native view over the webview, so menus and dialogs hide it behind a JPEG snapshot, screenshots hide only the shot tab and ack by name (700ms cap), and coordinates are multiplied by zoom.
- The element picker is parked (`PICKER = false`); do not port it.

**Snapshots.**
- `browser-start`: local servers, recents, cards.
- `browser-loading-toolbar` on light and dark page colours.
- `browser-suggestions`.
- `browser-device-iphone`.
- `browser-download-chromium` (progress and failed).
- `browser-stopped-server`.
- `browser-recording`.
- `browser-settings-profiles`.

**Hard in a native toolkit.** The embedded browser itself. OpenCode's `packages/desktop/crates/browser-pane` (about 39k lines) is a Rune element that streams frames from an out-of-process CEF sidecar, `apps/browser-engine` (about 46k lines), with `crates/browser-policy` (about 5.6k). Keep `packages/desktop/LICENSE` and `THIRD_PARTY_NOTICES.md` with anything taken. Because the page is composited by Rune, the hide-and-snapshot workaround should not be needed. What it would need from us (from a skim, not verified by building):
- Engine delivery: it fetches from a build-time `OPENCODE_BROWSER_ENGINE_SOURCE` and trust setting (`OPENCODE_BROWSER_ENGINE_BIN` in debug only). We need our own hosting.
- Codecs: our CEF build has H.264 and AAC (`monorepo-labs/dray-cef`); theirs may not. Both are CEF 158.
- Agent commands: the app must still answer `host_call`. `automation.rs` speaks CDP, and `browser-policy/cdp.rs` has an allow-list that may block verbs we use.
- Also: screenshots, recording, per-task profiles, history, localhost forwarding.
- It depends on `browser-extensions`, `net-trust` and `opencode-i18n`, which come along or get cut.
