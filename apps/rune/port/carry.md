# Carrying settings over

What today's app (Tauri) keeps on the reader's machine, and what `crates/carry` does with it.

## Where it is

| | Settings | The window's place |
|---|---|---|
| Linux | `~/.local/share/com.yogesh.dray/localstorage/tauri_localhost_0.localstorage` | `~/.config/com.yogesh.dray/.window-state.json` |
| macOS | under `~/Library/WebKit/com.yogesh.dray/WebsiteData/`: the same name up to 13, `localstorage.sqlite3` in a hashed folder from 14 | `~/Library/Application Support/com.yogesh.dray/` |
| Windows | in `%LOCALAPPDATA%\com.yogesh.dray\EBWebView\Default\`: `Local Storage\leveldb`, or the file `LocalStorage` | `%APPDATA%\com.yogesh.dray\` |

WebKit's is SQLite with UTF-16 values, its newest rows in the `-wal` beside it. WebView2's is a LevelDB or, in newer ones, SQLite with values of 350 bytes and up packed with zstd. Microsoft picks which, machine by machine. Where both are there the one last written is read, as with a Mac's two, or the other where that holds nothing of the app's, and the word on leaving Beta goes into both. Linux's and WebView2's LevelDB have been read off machines that ran the app. The others were read from real stores, and their folders are from what is known of them.

Everything in `~/.dray` (dictation, sign-ins, trackers, the vault, machines, bots, drafts, projects) is the server's and both apps read it there. Dray Island's own settings too.

## Rules

- Once, before anything reads a preference. `dray.carried` in `rune-ui.json` says how far it got: `all`, `settings` (all but the work in hand, below), `none` or `missed`. A store that could not be read, or was not where that app should have left it, is `none` and tried on one more launch, then `missed` for good. A version that finds the right place can look for `missed`. By then this app has stars and a window of its own, and those stand.
- A release build does this whatever `DRAY_HOME` says: today's app keeps one store for them all.
- The store is copied and the copy read, so nothing is written to and the other app may be running. One word is, and only as the reader leaves Beta and that app takes this one's place: `ade.updateChannel` becomes `stable` there (`back.rs`), as [packaging](../packaging/README.md#leaving-beta) says. Not while that app is open.
- `ade.updateChannel` comes over as `beta` alone. `stable` is what no word means there, and here it would hand a reader who installed a beta by hand straight back.
- What this app already holds stands. Onboarding marks, stars and sandbox picks each go together or not at all.
- A value that says nothing here is skipped. In a list, only the odd entry is.
- A reader with settings is no newcomer, so What's New tells them of what came since.

## What comes over

Every `ade.*` and `dray.*` name React keeps, under the same name. Most are JSON there and the same value here. These are words with no quotes there, and text here: `ade.theme`, `ade.mode`, the sign-in and onboarding marks, `dray.useDays` (text that holds JSON, in both), `dray.lastSignInMethod`, `dray.addServerOrg`, `dray.cloudPageOrg`, `dray.cloudOrg.<slug>`.

The window's place becomes `window`. Its file has no scale: on a Mac and on Wayland, which place windows in points, it opens as new and is then sized and moved.

## What stays

- **What is read again anyway:** `ade.fxModels`, `ade.githubRepos`, `dray.pictureSizes`, `dray.pictureRefused`.
- **Work in hand while the other app is open:** `dray.botMoves` and `ade.boatHeld`. It sees to both itself, and two apps on one bot's move could undo it. They come over on the first launch that finds it shut, if they are still there. A held prompt goes into the message box, and into that app's too if the reader opens it after, but neither ever sends it by itself. A move both apps hold ends the same whichever asks: the servers keep how it went, by its id.
- **A developer's own:** `dray.pretendHoliday`, `dray.holidayMoves`, `dray.dev.faceFinish`.
- **The browser's profiles, sign-ins, history and tabs.** They are in `~/.dray/browser` and hold cookies. This app's browser keeps its own in `~/.dray/pages`.

None of what comes over is secret: no token, key or password is kept there.
