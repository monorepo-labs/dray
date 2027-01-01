# Dray's browser engine

The program that runs Chromium for `ui-pages`. It is OpenCode's `apps/browser-engine`, at the commit `apps/rune/Cargo.toml` pins, with our changes:

- `engine.patch`: edits to their files.
- `src/`: files of ours, copied in beside theirs.
- `VERSION`: the engine's number, and the sum of what it was given for.

**A build with no `OPENCODE_BROWSER_ENGINE_SOURCE` has no browser**: `ui-pages` says so and fetches nothing. Without that check the client would fetch OpenCode's engine from opencode.ai.

## What we change

| Theirs | Ours |
|---|---|
| One profile on disk; the rest live in memory | A profile is a folder of its own that lasts, as many as asked for |
| A pop-up is refused and its address handed over, so `window.open` gives `null` | The pop-up is kept and becomes the tab, so `opener` and `postMessage` work |
| A pop-up needs a click made by hand | A `dray browser click` counts too. One nobody clicked for is still refused |
| A link opened in a new tab by a middle click, Ctrl, ⌘ or Shift loads as an address the reader typed: another site gets its `SameSite=Strict` cookies, no site a `Referer`, and the tab an opener | The page itself opens it, by a click on a copy of the link, with no opener. Ctrl, ⌘ and the middle button open it behind, Shift in front |
| A page's own file (`blob:`) or an address over 16 KB is refused in a pop-up | Both open |
| No DevTools | DevTools in a window of its own |
| On a Mac nobody reads the events of the engine's own windows: DevTools and the print panel hear no click and no key, a panel outlives an app that dies, and quitting with DevTools open can crash the engine | `src/mac_windows.rs` hands them over, brings a new window to the front, and takes them all down the moment the app is gone. ⌘W closes one, ⌘Q asks Dray to quit |
| An engine whose main loop is stuck stays for good | It ends itself 25 seconds after its app left, on every system |
| Zoom by Chrome's presets | A level at a time, from -5 to 7. `SetZoom` is ignored on a profile, and `Pages` turns the client's Ctrl+wheel presets into levels |
| An app that dies while its page asks something leaves the engine stuck, and every launch after it without a browser | The question is let go, and the engine carries on |
| Cookies reach the disk when Chromium gets to it | `flush` writes a profile's at once, for a copy |
| A page's menu can't undo, redo, print or show the source | It can. Print is the system's own dialog, and the source opens in the system's text editor |
| On a Mac, Chromium asks to show notifications of its own as it starts, in the engine and in its Alerts helper | macOS is never asked. The app turns down a page that wants to show one, as nobody would see it |
| OpenCode's names and ids on the Mac, and a helper app for each of Chromium's jobs | "Dray Browser" and one "Dray Browser Helper", `com.yogesh.dray.browser-engine`, our team, and a Keychain item of our own |
| `Emulation.*`, clipboard keys, and `Runtime.evaluate` without a frame are refused | Five calls pass: set and clear a page's size, a key press, `Runtime.evaluate` on the page itself, and `Page.close`, which lets a page ask before it leaves |
| Extensions run in one profile, OpenCode's own | They run in every profile of ours that is open, each with its own copy of what it saves (`src/extensions/profiles.rs`). A tab waits for its profile's extensions, so an ad blocker has the first page too |
| Adding an extension starts the engine again, and turning one off deletes what it saved | Any of it happens while the pages stay up (`Profiles::want`), and one that is off keeps all it saved (`src/extensions/switch.rs`) |
| Chromium runs the extensions it was started with alone | It runs any it is given, and `--disable-default-apps` keeps out those other programs left on the machine |
| An extension that is removed says goodbye on a page in a Chromium window | It doesn't (`setUninstallURL` in `extensions/shim.js`) |
| Each start is an extension's first, as Chromium forgets the copy the last one loaded | It is told it was updated, so its welcome page opens once in a profile (`dray-extensions` there) |
| An extension finds the tabs opened after it | It finds those that were open before it too |
| An extension that starts itself again, as Bitwarden does when it locks, is off from then on | A profile is in Chromium's developer mode, which lets it (`allow_reloads`) |
| A picture is taken of a page whatever extension shows something on it | It is refused while one does: a password manager's menu lists sign-ins |
| Agents may use a page whatever an extension wrote into it | A page an extension filled a password into is closed to agents until its document is gone (`src/fills.rs`, `src/fills.js`) |
| The Chrome Web Store's pages get Chromium's own calls to add, switch and remove extensions | They get none, and agents get nothing from those pages: only the app changes extensions (`src/store.rs`) |
| With an extension on, a page that opened a pop-up stands still, waiting for a debugger | It is told to go on (`stuck_openers` in `src/dray.rs`) |

**A change to the extensions loads no page again.** The app sends which are on and which are off (`"op": "extensions"`), and each open profile goes there by itself. DevTools can add one and remove one, but not turn one off: a tiny extension of ours, there for that moment alone, asks `chrome.management` to. As in Chrome, one that is turned off stops blocking and closes its own tabs at once, and what it put into a page stays until that page is loaded again; one that is new reaches an open page when that is loaded again, unless it puts itself there. With the first extension that watches requests, or the last, Chromium hands the page a new way out to the network, and a request sent in that very instant may be lost. Streams already running carry on. The files are checked first either way, and a change that fails is logged and comes right at the next start.

What agents are kept from is in one place, `agent_may` in `src/engine/dray.rs`: an extension's pages, its frames in a page, the worlds of its scripts, and the Chrome Web Store. A call says `"by": "reader"` for a key the reader pressed, and that alone gets past it.

**A filled page is closed to agents.** `src/fills.js` goes into every extension's copy ahead of its own scripts, and into an open page ahead of any script one puts there (`executeScript` in `extensions/shim.js`). It runs in the world they do, and tells the engine before a password lands in a field. From then on `src/fills.rs` refuses every call an agent makes on that tab, and drops the answer to one already on its way: reading, a picture, a script, a click, moving on. A picture is handed over only once every frame has spoken since it was taken, and none is taken for a second after the page goes, as its pixels may still be up. It ends once the tab has another document and the filled one can't come back by Back. A form sent without a new page stays closed until the page is left. `Dray.filled` tells the app. An extension's fill is refused in a page an agent ran a script of its own in (`"by": "script"`), or a pop-up of such a page, until that page is loaded again.

The client is unchanged, so ours are carried in fields it already sends: a profile and a pop-up's opener in `ContextKind::Preview`, an extension's page and its request there too, our calls in the params of `Page.getLayoutMetrics`, our rows of a page's menu as an extension's. `src/dray.rs` and `../src/pages.rs` are the two ends (`page_menu.rs` in `parts/browser`, for the menu). `hello` tells our engine from theirs; raise `VERSION` when a call changes shape.

## Build and run

```bash
engine/build.sh ~/dray-engine          # about a minute once Chromium is down; 3 GB of disk

export OPENCODE_BROWSER_ENGINE_SOURCE=file://$HOME/dray-engine/index.json
export OPENCODE_BROWSER_ENGINE_TRUST=local
cargo run -p ui-pages --example page -- https://example.com
cargo test -p ui-pages --test engine -- --ignored
cargo test -p ui-pages --test extensions -- --ignored   # wants the internet
cargo test -p ui-pages --test fills -- --ignored
cargo test -p ui-pages --test quiet -- --ignored
cargo test -p ui-pages --test links -- --ignored
cargo test -p ui-pages --test last -- --ignored
cargo test -p ui-pages --test crash -- --ignored   # Linux alone
cargo test -p ui-pages --test memory -- --ignored  # wants WebGL, so a graphics card
```

These are read at run time by a debug build alone.

**On a Mac** with no certificate named, `build.sh` leaves the app itself, in `<out-dir>/dray-browser-engine`, and no index. Run it in place, with any source and trust set, since a build with none has no browser:

```bash
export OPENCODE_BROWSER_ENGINE_SOURCE=file://$HOME/dray-engine/index.json
export OPENCODE_BROWSER_ENGINE_TRUST=local
export OPENCODE_BROWSER_ENGINE_APP="$HOME/dray-engine/dray-browser-engine/OpenCode Browser Engine.app"
```

`OPENCODE_BROWSER_ENGINE_BIN` does the same with a program on any system.

A release build reads neither. Build the app with any source and `OPENCODE_BROWSER_ENGINE_TRUST=sha256:<64 zeros>`, and put the engine's app in `<home>/pages/state/engine/browser-engine/<CFBundleVersion>/`.

First tried on an M1 on 25 December 2026: ten minutes at low priority, 2 GB of disk.

**Two apps in one on a Mac.** The client looks for `OpenCode Browser Engine.app/Contents/MacOS/opencode-browser-engine` with Chromium's framework in its `Frameworks`, and macOS shows a person the name of the folder. So that program only becomes `Frameworks/Dray Browser.app`'s, in the same process (`become_dray`), and `live_in_the_outer_bundle` gives the outer path where Chromium asks for the main bundle's: its helpers' sandbox reads nothing outside that.

**After a rebuild under the same number, delete the installed one**, or the old one runs on: the client goes by the version. An engine still running is ended by the next app to start (`end_last` in `../src/pages.rs`), so an updated app never joins the one from before. The example keeps its own in `~/.dray-rune/browser`.

## Its version

The client takes only revision 76, its own last one, and compares Chromium's three numbers. So ours goes in the third, in thousands under Chromium's: **`158.0.7001.76`** is our first engine over 158.0.7. Settings shows Chromium's own (`chromium_version` in `../src/pages.rs`).

**After any change here, run `./version.sh --raise`.** It moves the number and keeps the sum of the patch, the sources and the pin. A change to how it is built is not in that sum: raise it by hand, or a release finds the number out already and ships the old one. `cargo test` fails until it is run, and `build.sh` refuses. Once a number is out, raise it for good: two engines under one number are one engine to whoever has the first.

## Publishing

`build.sh` makes one archive, `Dray-Browser-<version>-<target>`, on the system it is for:

| Target | Where | What it wants |
|---|---|---|
| `linux-x64`, `linux-arm64` | Ubuntu 22.04 of that arch, or the engine asks for a newer glibc than the app | `cmake`, `ninja`, `jq`, `zstd` |
| `macos-arm64`, `macos-x64` | either Mac | `cmake`, `ninja`, `jq`; `MAC_APP_SIGN`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` |
| `windows-x64` | Windows, in Git Bash | Visual Studio's C++ tools, `cmake`, `ninja`, `jq`, PowerShell 7 |

Then `index.sh <dir>`, with all five in one folder, writes the one `index.json`, and `trust`, the rule each system's app is built with.

- **Two variables in every build of the app**: `OPENCODE_BROWSER_ENGINE_SOURCE`, where the index is, and `OPENCODE_BROWSER_ENGINE_TRUST`, that system's line of `trust` (`macos`, for both archs). A release build ignores both at run time, and does not compile with the first and no `sha256:` in the second: left to itself, the client would trust OpenCode's signature. `OPENCODE_BROWSER_CEF_TRUST` is for a download in two halves, which ours is not.
- **An index stays where it was put, in a folder named by its version**, and the app names that very one. An app takes only the engine it was built with (`sha256:`), so the two always speak the same calls, and one index that moved on would leave every older app without a browser. A new engine reaches readers with a new app.
- **On a Mac too**, where our signature alone would let an updated app start on the old engine. The engine is signed and notarized all the same: macOS asks for that, and the engine opens its Keychain item only as a program of our team's (`7WYP3LRDL8`).
- **Chromium with codecs** comes from `github.com/anomalyco/cef-builds` and is checked by SHA-256 at build. No reader's machine fetches it from there: it is in our archive. If those are ever taken down, `CEF_DIST_BASE_URL` names another place to build from.
- **It wants macOS 13**, where the app opens on 11. The outer folder and the program in it keep OpenCode's names until the client's change; macOS shows a person ours.

## Moving the pin

`build.sh` reads the new commit by itself. If `engine.patch` no longer applies: apply it with `git apply --3way` in the checkout, fix, then write it again with `git diff <pin> -- packages/desktop`, leaving our own files out. Set the first line of `VERSION` to the new Chromium's number and the client's new revision (`158.1.2000.77` for 158.1.2 and 77), run `./version.sh --raise`, and the live test after.
