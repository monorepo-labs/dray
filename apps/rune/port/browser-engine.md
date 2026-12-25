# Browser: porting Dray's browser onto OpenCode's crates

Read from code only, before any of it was built. [The engine's own README](../crates/pages/engine/README.md) says what was built since, and wins where the two differ. What a real run on Linux showed:

- The four gaps are closed by a patch to the engine. The client needed none.
- `Runtime.evaluate` was not free as said below: the engine wants a verified `contextId`, so ours passes it through.
- A reply waits behind the page events before it. Whoever drains neither gets nothing.
- Chromium makes no tab on a profile until it has read it from the disk, so the engine holds a new tab's messages until then.
- Two tabs in one spot need two element keys, or the second gets no input.
- Top-level `blob:`, `data:` and `file:` pages are refused by `browser-policy`. Today's browser opens them.
- On macOS an unset source still downloads from opencode.ai. `ui-pages` stops that.

Path roots used below:

- `OC/` = `packages/desktop` in anomalyco/opencode (commit `e60e25eddc52`)
- `DR/` = `apps/desktop`
- `RUNE/` = anomalyco/rune

## Short answer

- The page-script and input verbs of `dray browser` map onto their engine as it is.
- Four gaps need edits to the engine itself: lasting profiles, sized screenshots and recording, DevTools, and popups that keep their `opener`.
- So we need our own engine build, signing and download index. Their published engine can only serve a first version without those four.
- Keep Dray's `DR/src-tauri/src/browser/automation.rs`. Write a third backend for it over `BrowserHost`. Do not take `OC/features/browser`.
- The Rune app can ship before this is done. If its hello does not claim the browser, the server uses headless Chromium.

## 1. How it works

### Processes

- The browser is not inside the app. `OC/apps/browser-engine` is a separate program that runs CEF windowless (off-screen).
- `OC/crates/browser-pane` is the client in the app. Its main type is `BrowserHost`.
- The first page opened starts the engine. If it is not installed, the pane downloads it, checks it, then runs it (`OC/crates/browser-pane/README.md`, `src/installer.rs`, `src/sidecar.rs`).
- `BrowserHost::fetch_in_background` can download it quietly after the first frame.
- The engine stays up for 15 seconds after its last app disconnects.
- Dray today is different. CEF runs inside the app, as native child windows over the webview (`DR/src-tauri/src/cef/cef.rs`).

### Protocol

- One JSON message per line, over a private Unix socket. The folder is mode 0700. Windows uses AF_UNIX through `uds_windows` (Windows 10 1803 or later).
- App to engine: `HostMsg` in `OC/crates/browser-pane/src/protocol/host.rs`. Engine to app: `EngineMsg` in `src/protocol/engine.rs`.
- The app sends `Hello` with what it supports. The engine answers `Ready` with about 35 capability flags.
- App and engine must match on `ENGINE_REVISION` (`src/installer.rs`, now 76). The engine version is `<cef>.<revision>`, for example `158.0.7.76`.
- `BrowserHost` lives in UI state and is polled (`poll()`, `poll_slice()`), with wakers. It has no async calls.

### Frames

| OS | Normal path | Files |
|---|---|---|
| macOS | `IOSurface` sent over a Mach port, no copy | `browser-pane/src/mach_pipe.rs`, `browser-engine/src/mach_tx.rs` |
| Windows | 4 shared D3D11 textures per tab, plus a shared fence | `browser-engine/src/d3d_frames.rs` |
| Linux | GPU copy by EGL into 3 linear dmabufs per tab, file descriptors sent on the socket | `browser-engine/src/dmabuf_frames/`, `browser-pane/src/dmabuf.rs`, `fd_lines.rs` |

- Fallbacks, in order: pixels uploaded into a dmabuf (Linux), shared memory with changed rectangles, then base64 images on the socket.
- The page is a normal Rune element: `BrowserHost::surface_el` (`src/surface.rs`). Menus and tooltips can draw over it, and split panes work on every OS.
- That removes Dray's stills, occlusion checks and pins. Today's split browser is Mac only.

### Where the engine comes from

All set at build time, in `OC/crates/browser-pane/src/source.rs`:

| Variable | What it sets |
|---|---|
| `OPENCODE_BROWSER_ENGINE_SOURCE` | Address of the index. `https:`, loopback `http:`, or `file:` |
| `OPENCODE_BROWSER_ENGINE_TRUST` | How the wrapper is trusted |
| `OPENCODE_BROWSER_CEF_TRUST` | How the CEF part is trusted |
| `OPENCODE_RUNE_BUILD_CHANNEL` | `dev`, `stable`, `latest`, `beta` or `local`. Any other value stops the compile |

- Default index: `https://opencode.ai/update/api/{latest or dev}/browser-engine/opencode`. A release build with no channel has no source at all.
- Archive addresses come from the index, so the archive host is whatever the index names. A remote index cannot point at `file:` or loopback.
- The index lists targets as `<os>-<arch>` (whole), `-cef` and `-wrapper`, for Windows, macOS and Linux on x64 and arm64. Each has a URL, size and SHA-256.
- Debug builds can override at run time: `OPENCODE_BROWSER_ENGINE_BIN`, `_APP`, `_SOURCE`, `_TRUST`, `OPENCODE_BROWSER_SOCKET`. Release builds ignore them.
- So yes, we can point it at our own build with no code change: [the engine's own README](../crates/pages/engine/README.md#publishing) says how.

### Trust rule

- Size and SHA-256 are always checked against the index. Archives are capped at 512 MiB.
- `publisher:<id>` checks the signature. macOS: `codesign --verify --deep --strict` for that team. Windows: Authenticode on every `.exe` and `.dll`.
- `sha256:<hex>` pins one archive. `local` skips the check, for development.
- Default on macOS: `publisher:5NZ4Q7NXJ4`. Default on Windows: `publisher:Anomaly Innovations, Inc https://anoma.ly/`.
- Linux has no default. The build must pin a hash for the wrapper and one for CEF. So each new Linux engine needs a new app build.
- The trust used is saved beside the install and checked again at each start.

### Sizes

- Download shown to the reader: 128 MB macOS, 131 MB Linux, 142 MB Windows (`ENGINE_DOWNLOAD_MB` in `installer.rs`).
- CEF is about 127 to 142 MB of that. The wrapper is about 1.8 to 3.4 MB (`OC/docs/releasing.md`).
- A new revision on the same CEF downloads only the wrapper.
- Unpacked size is not stated anywhere I read.
- Dray's own CEF archives today are 141 to 182 MB (`DR/src-tauri/src/chromium.rs`).

### Every host it fetches from

| Host | When | Can we change it |
|---|---|---|
| `opencode.ai` | The index. Once after the first frame, then hourly while no engine is listed. Not again once installed, until a page opens | Yes, build variable |
| The archive host | Engine download | Yes, our index names it |
| `clients2.google.com` | Installing a Chrome extension (`browser-extensions/src/crx.rs`) | Goes away if we cut extensions |
| `edge.microsoft.com` | Installing an Edge extension, same file | Same |
| `www.google.com` | A search typed in the address bar (`browser-policy/src/lib.rs`) | Source edit |

- Whatever page the reader opens is fetched too, of course.
- The engine turns off Chrome's own background fetches: updater, Safe Browsing, sync, field trials, autofill (`browser-engine/src/cef_runtime.rs`).
- At build time, their scripts fetch CEF from `github.com/anomalyco/cef-builds` releases, pinned by SHA-256. `CEF_DIST_BASE_URL` changes the host. That build has H.264, AAC and HEVC.
- A plain `cargo build` of the engine instead lets `cef-dll-sys` fetch Spotify's stock CEF, which has no H.264 or AAC.

### Our CEF does not fit as it is

- Dray's build is CEF 158.0.6, from `monorepo-labs/dray-cef`. Theirs is 158.0.7 (`cef = 158.1.0`).
- Either we build 158.0.7 in `dray-cef` (12 to 21 hours per platform, says `DR/docs/browser.md`), or we use the `anomalyco/cef-builds` archives. Theirs include Windows arm64 with codecs, where Dray takes the stock build today.

## 2. What to take

### Crates

| Crate | Lines of Rust | Take it? |
|---|---|---|
| `crates/browser-pane` | 38,874 | Yes |
| `apps/browser-engine` | 45,578, plus about 1,900 of scripts | Yes |
| `crates/browser-policy` | 5,609 | Yes |
| `crates/net-trust` | 2,081 | Yes. TLS and download trust |
| `crates/authenticode` | 32 | Yes. Windows signature check, wraps `rune-update` |
| `crates/tar-zst` | 6 | Yes. Wraps `rune-update` |
| `crates/browser-extensions` | 4,862, plus a 905-line `extensions/shim.js` in the engine | Cut if we can. The engine compiles three of its files by path |
| `crates/leveldb-ro` | 1,034 | Only for importing data from other browsers |
| `crates/opencode-i18n` | 2,176, plus about 20 MB of locale files | Cut. The pane uses it in two places |
| `features/browser` | 31,313 | No |
| `apps/desktop/src/surfaces/browser` | 4,131 | No |

- `features/browser` needs OpenCode's kernel, kit, UI, servers and storage crates, and speaks OpenCode's own browser RPC. Use it as a reference, mainly `exec/*`.
- `browser-pane/src/tools/snapshot` builds a snapshot from the accessibility tree. It is optional. Dray's snapshot already works by page script.

### Keep the folder layout

- The engine includes files from `browser-pane` (`src/device.rs`) and `browser-extensions` (`src/icon.rs`, `integrity.rs`, `manifest.rs`) with `#[path]`.
- `scripts/package-linux.sh` reads `ENGINE_REVISION` from `browser-pane/src/installer.rs`, and `crates/opencode-i18n/locales/locales.json`.
- The engine is outside their workspace and has its own `Cargo.lock`. Keep it that way, so its CEF build never touches ours.

### Rune revision

- They pin `591bc516d500b169855c176a50eab40f38c11dec`.
- Ours is `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`.
- Checked with git in `RUNE/`: theirs is an ancestor of ours. Ours is 300 commits ahead.
- The parts these crates lean on (native surface, D-Bus, i18n, update) changed in 12 files, +1036 and -185. Not compiled, so the real breakage is unknown.
- Every Rune line must name one revision, or cargo builds Rune twice and the types do not match.
- Rune crates needed: `rune`, `rune-sha`, `rune-deflate`, `rune-update`, `rune-i18n`, and `rune-dbus` on Linux.
- Toolchain: theirs is 1.99.1, ours is 1.100.1. Both use edition 2024.

### Native dependencies

- Pane: SQLite in C (`rusqlite` 0.41, bundled), `ring`, `ureq` with rustls, `windows` 0.62.
- Engine: CEF, `cef-dll-sys` (needs cmake and ninja), `objc2` on macOS, `windows` 0.62.
- Linux opens Vulkan, EGL and GBM at run time. The engine links with `-rpath,$ORIGIN`.
- Windows needs `editbin` in the build, to raise the stack size of `bootstrap.exe`.
- `ring`, `rustls` and `ureq` are already in `apps/rune`'s lock. `rusqlite` is new.
- Their workspace turns on `serde_json`'s `preserve_order`. Cargo would turn it on for `dray_core` too, which can change key order in files Dray writes. Drop that feature.

### What features can cut

- Very little. `browser-pane` has `engine` (off by default, so without it the pane says Unsupported) and `faults` (tests).
- `browser-extensions` has `install`, on by default.
- No feature turns off extensions, cookie import, history, preview or prefetch. Those cuts are source edits.
- Best cuts, in order: `opencode-i18n`, `browser-extensions` with its shim, the Electron cookie migration (`cookies/electron*.rs`), `preview`, then history with SQLite if we keep `dray-history.json`.
- Each cut makes taking later fixes from them harder. Cut `opencode-i18n` first and stop there until the browser works.

## 3. Verbs and calls

### The rules that decide most rows

- The app calls `BrowserHost::send_cdp(tab, method, params, None)`, then polls `take_cdp_response(id)` and `pop_cdp_event`.
- The allow-list is in `OC/crates/browser-policy/src/cdp.rs` and `agent.rs`. App and engine both check it.
- Not `send_typed_cdp`, which runs no page script without the id of a context the engine has checked. That one is only for `Page.enable` and `Runtime.enable`, without which no console line or navigation arrives.
- Allowed, and used by Dray: `Runtime.evaluate`, `Input.dispatchMouseEvent`, `Input.insertText`, `Input.dispatchKeyEvent`, `Page.captureScreenshot`, `Page.getLayoutMetrics`.
- Refused, and used by Dray: `Emulation.setDeviceMetricsOverride` and `clearDeviceMetricsOverride`. All of `Emulation.*` is refused.
- Also refused: `Browser.*`, `DOM.setFileInputFiles`, `Page.navigate`, `Page.reload`, middle click, and copy, cut and paste keys.
- Reply limits: 1 MiB for page script, 16 MiB for the rest.
- Input is refused while a prompt covers the page.
- An agent-driven tab is blocked on a site where the reader granted location, notifications or clipboard read.

### Every `dray browser` verb

Verbs are from `browser_action` in `apps/cli/src/main.rs` and `BrowserAction` in `crates/dray-proto/src/lib.rs`.

| Verb | State | Notes |
|---|---|---|
| `open` | Works as is | `open_tab`, `navigate`. Dray allows agents http and https only, so keep that check |
| `back`, `forward`, `reload` | Works as is | Own methods, not CDP |
| `close`, `tab`, `tab new`, `tab close`, `tab <id>` | Works as is | Their tabs know no session, so Dray keeps the map. Their ids are `u64`, ours `i32` |
| `snapshot` (`-i`, `-c`, `-s`) and refs | Works as is | Page script. Refs are `data-dray-ref` attributes. Main frame only, as today |
| `find` (role, text, label, placeholder, alt, title, testid, first, last, nth) | Works as is | Page script |
| `get`, `is`, `wait`, `eval` | Works as is | Page script, 1 MiB answer limit |
| `scroll`, `scrollintoview`, `select`, `check`, `uncheck`, `focus` | Works as is | Page script |
| `click`, `dblclick`, `hover`, `type`, `fill` | Works as is | CDP input |
| `press` | Needs a change | Works, except copy, cut, paste and clipboard keys |
| `console`, `errors` | Done | From `Runtime.enable`'s events. The pane hands them to `logged` |
| `screenshot` | Done | Sized with `embed_resize`, below |
| `screenshot --full` | Done | `captureBeyondViewport` answers the first screenful over and over, since a page with no window cannot grow its surface. `backend/full.rs` takes it a screenful at a time and joins them |
| `set viewport`, `set device` | Done | Same as `screenshot` |
| `zoom` | Needs a change | The engine takes `SetZoom{factor}`. The pane only offers steps, so add a setter. Their zoom is remembered per site |
| `record start`, `record stop` | Done | Sized the same way |

Three ways to fix sizing. **The second is in, and works** on their published engine 158.0.7-76:

1. Allow the two `Emulation` calls for Dray, in the policy and the engine. Smallest edit, keeps `automation.rs` unchanged.
2. Resize the tab itself with `embed_resize(tab, w, h, scale)`. It is windowless, so this can work with no engine edit. The pane must hold its last frame meanwhile.
3. Their own `HostMsg::Emulate`. Poor fit: it cannot set the scale, and phone profiles also change the user agent.

### Other features

| Feature | State | Notes |
|---|---|---|
| Recording to video | Needs a change | They have none. Keep Dray's: a JPEG every 33 ms through `Page.captureScreenshot`, then `DR/src-tauri/src/recording.rs`. Keep the tab unthrottled. Frame rate not tested |
| Per-session tabs, the agent's own tab | Works as is | Stays Dray's own code |
| Marking a tab agent-driven | Needs a decision | `set_agent_driven` also refuses passkeys and sign-in prompts, and limits downloads to 5 MiB. Dray can leave it off |
| Profiles (shared, per task, named, copied, deleted) | Missing | One lasting profile per engine (`src/profile.rs`). Other kinds are memory only (`browser-engine/src/context/isolated.rs`) |
| Spaces | Missing | In Dray a space only picks a profile, so it follows profiles |
| Cookie import from other browsers | Works, and new to Dray | 15 browsers. Needs our own screen |
| DevTools | Missing | No message opens it. Dray's F12 window needs a new `HostMsg` that calls CEF's `show_dev_tools`. Not tested on a windowless engine |
| Discard idle tabs | Works as is | `hibernate_tab`, `wake_tab`. The 30-minute rule stays ours |
| Pick element | Needs a change | `toggle_inspect`, `drain_picked_elements`. Gives less than Dray's struct: no tag, attributes or styles. Dray's button is parked today, so low priority |
| Downloads | Works, needs UI | They ask the app for a save place. Dray has no download handler today |
| File inputs | Partly known | Agent uploads exist, at most 8 files of 5 MiB. No `dray browser` upload verb exists. How a person's file chooser opens was not traced |
| Page dialogs (alert, confirm, prompt, leave) | Needs a change | The app must draw and answer them, or the page hangs. Agent tabs need an auto-answer |
| Permission and password prompts | Needs a change | Same, `answer_permission` and `answer_auth` |
| Right-click menu, find in page | Works, needs UI | Data comes from the engine, drawing is ours |
| `window.open` popups | Needs a change | A step back from today. They always cancel the popup and send `PopupOpen{url}`. The page gets `null`, so sign-in popups that talk to `opener` break. Dray returns a real window |
| Passkeys | Limited | Refused on macOS and Linux. Windows shows the system dialog |
| History | Works, different file | SQLite per profile root. Dray uses `dray-history.json` per profile |
| Page favicon and load error | Works as is | On `TabSnapshot` |
| Page background colour | Missing | Dray's `TabInfo.background`. Can be read by page script |
| App shortcuts while the page has focus | Works as is | `set_shell_shortcut` replaces the `cef_key` event |

### Calls the server sends the app

The server sends `{"call":n,"cmd":...,"args":...}`. The app answers `{"reply":n,"ok":...}` or `{"reply":n,"err":...}`.

| Call | Belongs to | State |
|---|---|---|
| `request` with `Browser{session_id, action}` | Browser | Needs a change: works once the new backend exists |
| `close_session` | Browser | Works as is: close that session's tabs when a task settles |
| `request` for the machine list, `reload_servers` | Machines part | Not the browser |
| `start_cloud_machine`, `drop_cloud_machine`, `extend_boat` | Machines part | Not the browser |
| `island_links`, `show_session`, `selected_session` | App shell | Not the browser |
| Dictation calls (`crate::transcription::HOSTED`) | Dictation part | Not the browser |

One loop answers all of them. A call the app does not know must return an error, never silence.

### App commands to write again

These are the browser entries of `APP_COMMANDS` in `DR/src/lib/transport.ts`.

- Keep: open, tabs, history, activate, close, move, nav, devtools, pick, all profile and space commands, session spaces.
- Drop: layout, pins, shutter and snapshot. They exist only because today's page is a native window.
- Keep these events as app state: tabs, driven tab, recording, engine status, profiles.

## 4. Working with our server

### The hello

- The app connects with `{"v":1,"token":...,"host":{"browser":true},"client":"desktop"}` (`DR/src-tauri/src/servers.rs`).
- Today `browser` is true when built with the `cef` feature. In the Rune app it should be true only when the engine can run on this machine.
- With `browser` false the server uses headless Chromium (`host_browser` check in `DR/src-tauri/src/orchestration.rs`). That is the fallback for the first releases.
- The newest host answers. When a host drops, every waiting call gets an error.

### Which server can call back

- Only the app's own server can: `dray --serve`, through `run_mac` in `DR/src-tauri/src/serve.rs`. It calls `listen` with `hosts` true.
- `dray-serve` passes `hosts` false, so it ignores the host part of a hello. So does Remote access.
- The code is also behind the `desktop` feature, which brings Tauri with it. `apps/rune` depends on `dray_core` without it.
- So one of two things is needed: ship the current `dray` binary as the server, or move the host path out from behind `desktop`. The second is an edit to the core. Decide it for the whole port, since dictation and machines need it too.

### The backend

- `automation.rs` (1,815 lines) is one set of verbs over a small set of functions. `cef.rs` and the headless browser each supply them.
- The functions: `activate_tab`, `active_id`, `asleep`, `awake`, `browser_dir`, `close_tab`, `cover`, `emit`, `nav`, `open_url`, `relayout`, `reveal_for_input`, `send_cdp`, `set_zoom`, `tab_state`, `tabs_of`, `touch`, `uncover`.
- The backend calls back `automation::answer`, `navigated`, `log` and `forget`.
- `reveal_for_input` and `relayout` can be close to empty, since no native window needs moving. `cover` and `uncover` only hold the last frame.
- `automation.rs` is private to `dray_core` and pulled in with `#[path]`. The new crate can do the same, or `dray_core` can expose it. Do not copy it: two copies of the verbs would drift.
- A bridge is needed. Verbs run on tokio, `BrowserHost` lives on the UI thread. Send a command to the UI thread and wait on a one-shot channel.
- Replies come only while the app polls. The poll must keep running when the browser pane is hidden or the window is minimised, or agent verbs time out. Not tested.

### Profiles on disk

- Dray keeps `<home>/browser/profile-default`, `profile-<id>` and `<session-id>` (`DR/src-tauri/src/browser/profiles.rs`).
- Theirs uses one root with `Default` inside, and a lock file. A second engine on the same root gets a throwaway profile.
- To get Dray's profiles, add a lasting context kind to the engine. Each `cache_path` must sit directly under the root, a CEF rule Dray already follows.
- Cookie, permission and history code in the engine is written for the default profile only, so it needs a profile argument.
- One engine per profile would avoid that edit, but costs a whole Chromium per profile.
- Existing sign-ins may not carry over. On macOS the cookie key comes from a different place.
- Until then, never let the Rune app and today's app share one browser folder.

## 5. Licences

- `OC/LICENSE` is MIT, "Copyright (c) 2026 Anomaly". Keep the file beside the code we take.
- `OC/THIRD_PARTY_NOTICES.md`, entries that go with these crates:
  - CEF: BSD-3-Clause, Marshall A. Greenblatt and Google Inc. Goes with the engine.
  - The permissive Rust crates list: MIT, Apache-2.0, BSD, ISC (`rustls` family), CDLA-Permissive-2.0 (`webpki-roots`), bzip2, Unicode-3.0.
- Chromium's own `CREDITS.html` and `LICENSE.txt` ship inside the engine archive. The package scripts put them there. Keep them.
- Not needed: Ghostty (only `crates/terminal`), fonts, office, KaTeX, PsychoScript, the Hunspell dictionary.
- Not MIT-like: 14 MPL-2.0 crates are listed. None is named by the browser crates themselves. They come through Rune and the app. Check Rune's own notices for the port as a whole.
- H.264, AAC and HEVC carry patent licences apart from copyright. Dray already ships the first two, and `DR/docs/browser.md` records the question. HEVC would be new.
- Rename what readers see. MIT does not give the OpenCode name or marks. Names sit in the bundle id, helper names, usage texts, the Keychain item and the state folder `co.anomaly.opencode`.

## 6. Risks and size

### macOS

- The engine is its own `.app`: a main program, five helpers and the CEF framework. Each is signed from the inside out, then notarised and stapled (`OC/apps/browser-engine/scripts/package-release.sh`).
- It needs hardened runtime with JIT, unsigned memory, library validation off, microphone and camera.
- We must set trust to `publisher:<our team id>`. A release will refuse an engine signed by anyone else.
- `browser-engine/src/mac_app.rs` hardcodes their team and bundle id. With any other signature it uses a fixed, well-known cookie key instead of the Keychain. Change it, or cookies are effectively not encrypted.
- Microphone and camera prompts may name the engine, not Dray. Not tested.
- The script writes a `.zip`, but the app unpacks `.tar.zst`. The step between is in `.github/release/sign-macos-bundle.sh`, outside `packages/desktop`. Take it too, or write our own.
- Minimum macOS is 13.0.

### Linux

- They run the engine on X11, so XWayland on a Wayland desktop. Their Wayland path gives no shared GPU frames. A Wayland session with no XWayland is a risk.
- Fast frames need a real Vulkan GPU in the app. NVIDIA's own driver cannot make the needed buffers and drops to copying.
- Virtual machines and our Boat sandboxes use the software path. So a sandbox test never covers the fast path.
- `OPENCODE_BROWSER_DISABLE_DMABUF=1` turns the fast path off where tiles look broken.
- Ubuntu 24.04 blocks Chromium's sandbox unless an AppArmor profile is installed. The engine then runs without it. Dray's browser has no sandbox at all today, so this is no worse.
- The hash pin ties each engine to one app build.

### Windows

- The engine is CEF's `bootstrap.exe` renamed, plus a DLL. The Rust code is in the DLL.
- With `publisher:` trust every `.exe` and `.dll` must be signed by us. Until we have a certificate, use `sha256:`.
- Shared textures need Rune and the engine on the same graphics card. Laptops with two are the case to test.
- arm64 is supported.

### All

- About 90,000 lines we did not write, moving fast: the engine revision is already 76. Taking fixes later means merging.
- Pane, engine and Rune revision must move together.
- Every Chromium security fix becomes our job to rebuild, sign and publish, as it is with `dray-cef` today.
- An engine crash no longer takes the app down. That is better than today.

### Size of the job

No time estimate, since nothing was compiled. By pieces:

| Step | What | Size |
|---|---|---|
| 1 | Bring the crates in, move them to our Rune revision, cut `opencode-i18n`, rename | Unknown until it compiles. 12 changed Rune files matter most |
| 2 | One browser crate in `apps/rune`: `BrowserHost`, tab strip, address bar, page, start page, errors | Replaces about 3,500 lines of React (`BrowserPane.tsx` 1,560, `lib/browser.ts` 1,383, the rest small) |
| 3 | Backend for `automation.rs`, the UI-thread bridge, `close_session`, console logs | Replaces the useful part of `cef.rs` (3,129 lines). Much of that file is native windows and goes away |
| 4 | Sized screenshots and recording | Small, if resizing the tab works |
| 5 | Dialogs, permissions, passwords, downloads, right-click menu | New UI. Dialogs first, since a page hangs without them |
| 6 | Engine edits: profiles, popups, DevTools | The hard part. Profiles is the largest |
| 7 | Our engine pipeline: CEF 158.0.7, six targets, signing, index | New release workflow |
| 8 | Host calls without the `desktop` feature | Small edit in the core, shared with other parts |

Suggested order:

- First: 1, 2, 3, 4 and dialogs, against their published engine in a development build. This proves the approach on all three systems.
- Then: 7, then 6. Engine edits cannot ship without our own pipeline.
- Do not turn `host.browser` on in a release until screenshots, dialogs and popups work. Headless Chromium covers agents until then.

### Not checked

- Anything that needs running: frame rate, capture quality, DevTools, polling while hidden.
- Which engine revision their live index serves today. It must be 76 to match this clone.
- How a person's file chooser opens from a windowless page.
- Whether the crates compile on our Rune revision.
- The engine's unpacked size.
