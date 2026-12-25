# Dray's browser engine

The program that runs Chromium for `ui-pages`. It is OpenCode's `apps/browser-engine`, at the commit `apps/rune/Cargo.toml` pins, with our changes:

- `engine.patch`: edits to their files.
- `src/`: files of ours, copied in beside theirs.

Nothing is published yet. **A build with no `OPENCODE_BROWSER_ENGINE_SOURCE` has no browser**: `ui-pages` says so and fetches nothing. Without that check the client would fetch OpenCode's engine from opencode.ai.

## What we change

| Theirs | Ours |
|---|---|
| One profile on disk; the rest live in memory | A profile is a folder of its own that lasts, as many as asked for |
| A pop-up is refused and its address handed over, so `window.open` gives `null` | The pop-up is kept and becomes the tab, so `opener` and `postMessage` work |
| A pop-up needs a click made by hand | A `dray browser click` counts too. One nobody clicked for is still refused |
| A link opened in a new tab by a middle click, Ctrl, ⌘ or Shift loads as an address the reader typed: another site gets its `SameSite=Strict` cookies, no site a `Referer`, and the tab an opener | The page itself opens it, by a click on a copy of the link, with no opener. Ctrl, ⌘ and the middle button open it behind, Shift in front |
| A page's own file (`blob:`) or an address over 16 KB is refused in a pop-up | Both open |
| No DevTools | DevTools in a window of its own |
| Zoom by Chrome's presets | A level at a time, from -5 to 7. `SetZoom` is ignored on a profile, and `Pages` turns the client's Ctrl+wheel presets into levels |
| An app that dies while its page asks something leaves the engine stuck, and every launch after it without a browser | The question is let go, and the engine carries on |
| Cookies reach the disk when Chromium gets to it | `flush` writes a profile's at once, for a copy |
| A page's menu can't undo, redo, print or show the source | It can. Print is the system's own dialog, and the source opens in the system's text editor |
| On a Mac, Chromium asks to show notifications of its own as it starts, in the engine and in its Alerts helper | macOS is never asked. The app turns down a page that wants to show one, as nobody would see it |
| OpenCode's names and ids on the Mac, and a helper app for each of Chromium's jobs | "Dray Browser" and one "Dray Browser Helper", `com.yogesh.dray.browser-engine`, our team, and a Keychain item of our own |
| `Emulation.*`, clipboard keys, and `Runtime.evaluate` without a frame are refused | Five calls pass: set and clear a page's size, a key press, `Runtime.evaluate` on the page itself, and `Page.close`, which lets a page ask before it leaves |

The client is unchanged, so ours are carried in fields it already sends: a profile and a pop-up's opener in `ContextKind::Preview`, our calls in the params of `Page.getLayoutMetrics`, our rows of a page's menu as an extension's. `src/dray.rs` and `../src/pages.rs` are the two ends (`page_menu.rs` in `parts/browser`, for the menu). `hello` tells our engine from theirs; raise `VERSION` when a call changes shape.

## Build and run

```bash
engine/build.sh ~/dray-engine          # about a minute once Chromium is down; 3 GB of disk

export OPENCODE_BROWSER_ENGINE_SOURCE=file://$HOME/dray-engine/index.json
export OPENCODE_BROWSER_ENGINE_TRUST=local
cargo run -p ui-pages --example page -- https://example.com
cargo test -p ui-pages --test engine -- --ignored
cargo test -p ui-pages --test quiet -- --ignored
cargo test -p ui-pages --test links -- --ignored
```

These are read at run time by a debug build alone.

**On a Mac** `build.sh` leaves the app itself, in `<out-dir>/dray-browser-engine`, and no index. Run it in place, with any source set, since a build with none has no browser:

```bash
export OPENCODE_BROWSER_ENGINE_SOURCE=file://$HOME/dray-engine/index.json
export OPENCODE_BROWSER_ENGINE_APP="$HOME/dray-engine/dray-browser-engine/OpenCode Browser Engine.app"
```

`OPENCODE_BROWSER_ENGINE_BIN` does the same with a program on any system.

A release build reads neither. Build the app with any source and `OPENCODE_BROWSER_ENGINE_TRUST=sha256:<64 zeros>`, and put the engine's app in `<home>/pages/state/engine/browser-engine/<CFBundleVersion>/`.

First tried on an M1 on 25 December 2026: ten minutes at low priority, 2 GB of disk.

**Two apps in one on a Mac.** The client looks for `OpenCode Browser Engine.app/Contents/MacOS/opencode-browser-engine` with Chromium's framework in its `Frameworks`, and macOS shows a person the name of the folder. So that program only becomes `Frameworks/Dray Browser.app`'s, in the same process (`become_dray`), and `live_in_the_outer_bundle` gives the outer path where Chromium asks for the main bundle's: its helpers' sandbox reads nothing outside that.

**After a rebuild, stop the engine still running and delete the installed one**, or the old one runs on: the client goes by the version, and `<Chromium>.<revision>` stays the same. The example keeps its own in `~/.dray-rune/browser`.

## Publishing

What it needs, none of it done:

1. **A place for the archives and one `index.json` per channel**, over https. 128 to 142 MB per platform. R2 beside the app's own would do. The index names each archive with its size and SHA-256; `package-linux.sh` writes one for its own platform, so the six want merging.
2. **Three variables in every build of the app**: `OPENCODE_BROWSER_ENGINE_SOURCE` (the index), `OPENCODE_BROWSER_ENGINE_TRUST` and `OPENCODE_BROWSER_CEF_TRUST`. A release build ignores them at run time.
3. **Signing.** The Mac and Windows trust is `publisher:<id>`, so archives signed with our own certificates and our ids there. Linux has no signature: it takes `sha256:<hash>`, so **each new Linux engine needs a new app build**.
4. **A signed run on the Mac.** The ids are ours (`src/mac_app.rs`, `src/cef_runtime.rs`, both Mac scripts), but only an ad-hoc signed build was run, which never uses the Keychain. The outer folder and the program in it keep OpenCode's names until the client's change.
5. **A version that moves with our changes.** The client takes only revision 76, so a changed engine on the same pin looks the same as the last and is not offered. Either ship changes with a pin, or let the client's version carry a number of ours.
6. **Chromium with codecs** comes from `github.com/anomalyco/cef-builds`, checked by SHA-256 at build. Copy those archives, or build 158.0.7 in `dray-cef`.

## Moving the pin

`build.sh` reads the new commit by itself. If `engine.patch` no longer applies: apply it with `git apply --3way` in the checkout, fix, then write it again with `git diff <pin> -- packages/desktop`, leaving our own files out. Run the live test after.
