# Packaging

The Rune app as something a reader installs, on each system the Tauri app ships to: a `.deb` and an AppImage for Linux (x86_64, arm64), a universal `.app` in a `.dmg`, and an NSIS installer and an MSI for Windows (x86_64).

It takes the place of the Tauri app and does not sit beside it: the same name, id (`com.yogesh.dray`), version, file names and binary names, all read from `apps/desktop/src-tauri/tauri.conf.json` or copied from it. **Nothing here publishes.** No workflow calls it, and nothing uploads.

| | |
|---|---|
| `linux/build.sh [out]` | Both Linux packages, for this machine's arch. Needs Docker and node. |
| `linux/smoke.sh <out> deb\|appimage\|upgrade` | Installs and opens them in a clean container. |
| `bundle/build.sh` | The Mac or Windows ones, on a Mac or Windows. |
| `licences.mjs <triple>` | Every notice the build owes, as one text. |
| `server/` | The crate that keeps a server running for an installed app. |

**What has been run**: the Linux x86_64 packages, in a clean Ubuntu 22.04. **What has not**: the Mac bundle and the Windows installers have never been built from this app or opened, nor has anything on arm64. The Windows installer's script was generated and compiled on Linux, around the Tauri app's own binaries, and held the right files.

## What is in each

| | Linux | Mac | Windows |
|---|---|---|---|
| The app, which is also the server (`--serve`) | `usr/bin/dray-app` | `Contents/MacOS/dray` | `dray-app.exe` |
| The CLI, which the app copies out at launch | `usr/bin/dray-cli` | `Contents/MacOS/dray-cli` | `dray-cli.exe` |
| Dray Island | `usr/bin/dray-island` | `Contents/Helpers/Dray Island.app` | `dray-island.exe` |
| Notices | `usr/share/doc/dray/copyright` | `Contents/Resources/LICENCES.txt` | `LICENCES.txt` |
| `dray://` | the `.desktop` file's `MimeType`; an AppImage claims it at launch | `CFBundleURLTypes` | the installer's registry keys |

There are no file associations: today's app has none. What today's bundle has and this one does not:

- **`dray-helper`** and the CEF helper apps. The browser's engine is a program of its own, fetched on first use.
- **Dictation on the GPU on Linux, and on older CPUs.** Its engine is linked in and runs on the CPU. It wants AVX2, or Armv8.2 with dot product, and says so on a machine without. Today's Windows app is slower but runs on a Celeron with no AVX2; the core refuses one in any build without its `desktop` feature.
- **WebKitGTK, and GStreamer in the AppImage.** The app plays video through the system's GStreamer; a desktop with none shows no video. The `.deb` depends on it.

## How each is made

**Linux** is `dpkg-deb` and `mksquashfs` over one folder, compiled on Ubuntu 22.04 so the binary asks for no newer glibc than today's. The `.deb`'s Depends name only what today's already brings in: an installed Dray updates itself with `dpkg -i`, which fetches nothing. The desktop entry's `StartupWMClass` is `dray-rune`, the class Rune's window carries.

**Mac and Windows** go through Tauri's own bundler, which takes any binary and a config. Same `.app` layout, `.dmg`, installer, upgrade code, uninstaller and update archives as today, and the same variables for signing. `rune bundle` was the other choice: it packs one binary, writes no Depends and signs with `--deep`.

The usage strings (microphone, Bluetooth, camera, location) and entitlements are the Tauri app's own files, by path. `disable-library-validation` is there for a Chromium loaded into the app, which this one never does; try without it on a Mac.

**Build-time variables**, the ones a release passes: `POSTHOG_KEY`, `POSTHOG_HOST`, and for the browser `OPENCODE_BROWSER_ENGINE_SOURCE`, `OPENCODE_BROWSER_ENGINE_TRUST`, `OPENCODE_BROWSER_CEF_TRUST`. Each script says which are unset. `DRAY_CLI_VERSION` must stay unset.

## Signing

Nothing is decided here. What each step needs, all by environment and none of it in the repo:

| What | Certificate or key | Id | Step | Unset |
|---|---|---|---|---|
| Mac `.app`, its CLI, the `.dmg` | Developer ID Application, in the keychain (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`) | `APPLE_SIGNING_IDENTITY`, `com.yogesh.dray` | `bundle/build.sh`: the bundler runs `codesign`, inside out, with the hardened runtime | ad hoc |
| Dray Island in it | the same | its own id, from `apps/island/project.yml` | `apps/island/build.sh`, before the bundler, which signs nothing it only copies | ad hoc |
| Notarizing | an Apple ID with an app password (`APPLE_ID`, `APPLE_PASSWORD`) | `APPLE_TEAM_ID` | the bundler, then stapled | skipped |
| Windows `.exe`s, installers, uninstaller | none today; an Authenticode certificate or a signing service | none | `WINDOWS_SIGN_COMMAND`, with `%1` for the file | unsigned, as today |
| Every update file | Dray's minisign key (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) | the public half in `bundle/tauri.conf.json` and in every installed Dray | the bundler on Mac and Windows; `tauri signer sign <file>` for the `.deb` and AppImage | no update can be offered |
| Linux packages | nothing else, as today | | | |
| The browser's engine | the same Developer ID; Windows' as above; and an Ed25519 key for its index | OpenCode's team, bundle and Keychain ids, which must become Dray's | [its own README](../crates/pages/engine/README.md), apart from these | the browser says it has no engine |

macOS ties permissions to the certificate and the id, so a reader keeps microphone and folder access only if both stay as they are.

## From the Tauri app to this one

The packages are built so the reader's next update is this app. Nothing is moved: `~/.dray` is the same folder, read by the same core.

1. **The files.** The same id and names replace the old app where it is: `/Applications/Dray.app`, the `dray` package, the AppImage's own file, `%LOCALAPPDATA%\Dray`. On Windows the NSIS installer writes over the old folder, so an unused `dray-helper.exe` stays in it, past an uninstall too.
2. **The server.** One home has one server, held by `serve.lock`. The old app's is still running, from the old binary. The new app attaches to it, sees by `serve-port` that it was started from another build, and asks it to `restart_when_idle`. It ends once no turn runs, so no agent is cut off, and the new app starts its own.
3. **The Mac's launchd job** is the same label, file and text to the byte (a test holds them equal), so launchd starts the new binary by itself. Windows' `Run` key likewise.
4. **Settings** kept in the old app's web view come over on the first launch, from a copy ([port/carry.md](../port/carry.md)). The old app's own are left as they are.
5. **Going back** is installing the old app over this one, on the same folder. After an AppImage, stop this app's server first (Quit completely): the old app takes it for a `dray-serve` and leaves it running.

Running both at once on one home (this `.dmg` opened from Downloads, say) is safe: they share the one server, and each asks for its own build at most once a launch, so they cannot take turns restarting it.

## The server

`server/` is what the Tauri app's `main.rs` and `launchd.rs` do. Run with `--serve`, the binary is the server, with no window. Otherwise, in a release build alone, it keeps one on this home: launchd's job on a Mac, a child that outlives the app elsewhere, and on Windows a `Run` key too.

### What it can't do yet

The core knows an app's own server from a `dray-serve` by its `desktop` feature, which brings Tauri with it. Built without, this server takes itself for a `dray-serve` on some remote machine. **The first two must be settled before a reader gets this app**; all need the core to ask at run time instead (under Needs in the PR).

1. **On Linux it can't open a vault kept in the system keyring**, which is where today's app keeps its key. The secrets stay in `~/.dray`, locked: no passphrase opens them, and today's app still does. A new vault, on any system, asks for a passphrase and does not use the Keychain or Credential Manager.
2. **A new home gets no Dray bot.**
3. Dray Island can't dictate.
4. An agent's `dray browser` drives a headless Chromium and not the app's tabs. The server can't ask the app to show a session, or which one is up.
5. Phone alerts are not held back while the reader is at the computer.
6. Signing in to an agent goes the way of a machine with no browser: a code to type.
7. It updates this machine's agents by itself, where today the app does.
8. `tunnel-url`, the address of Remote access, is left behind when it stops.
9. Starting a Dray Cloud task from the CLI or a bot fails, saying to open Dray, though it is open.
10. Dray Island on a Mac shows no other machine's tasks, and no Boat alerts.

4, 9 and 10 are one cause: `serve::run` lets no client be the app or the island. Don't cure it by turning its `hosts` on. Remote access can front that same listener, so a client from outside could then claim to be either, and the island is given other machines' tokens. `run_mac` keeps a second listener for this machine alone.

## What `updates` needs

Every installed Dray reads `https://monorepo-labs.github.io/dray/stable.json` (or `beta.json`) and checks each file against the minisign key above. To land this app as an ordinary update, the feed must go on naming these files under these keys:

| Key | File | How it is swapped in |
|---|---|---|
| `darwin-aarch64[-app]`, `darwin-x86_64[-app]` | `Dray.app.tar.gz` | Replace the `.app`. A detached `sh` waits for this pid to end, 30s at most, then `open`s it. |
| `linux-<arch>`, `linux-<arch>-appimage` | the `.AppImage` | Write a file beside `$APPIMAGE`, rename it over, start it with `appimage::env_undo` and `safe_cwd`. |
| `linux-<arch>-deb` | the `.deb` | `pkexec dpkg -i`, then start `/usr/bin/dray-app`. |
| `windows-x86_64-nsis` | `Dray_<version>_x64-setup.exe` | Stop the server, run it with `/P /UPDATE /R`, exit. The installer starts the app. |
| `windows-x86_64-msi` | `Dray_<version>_x64_en-US.msi` | Stop the server, `msiexec /i <file> /passive /promptrestart AUTOLAUNCHAPP=True`, exit. No MSI on a beta: no entry, so no update. |

Each has its `.sig`, whose text goes in the feed.

For the job that fills in `ui_updates::updater`:

- **Which one am I.** `part_desktop::appimage::file()`; else a binary under `/usr` is the `.deb`; on Windows an `uninstall.exe` beside it is NSIS, else the MSI. The Tauri app reads a mark the bundler writes in its binary; this one has none, which is why the bundler is run with `--no-binary-patching`.
- **Download, check, then swap** only once the reader presses Restart. Report `ready`, and tag a failure `install` or `relaunch`, through `updater::report`.
- **Nothing for the server.** It restarts by step 2 above. On Windows alone it must be stopped first, since a running `.exe` can't be replaced: `part_desktop::server::stop()`, which also keeps `part-server` from starting it again, and `resume()` if the install fails.
- **Keep the binary's time.** Server and app tell builds apart by it.

## Choices for you

1. **Replace or sit beside.** Built to replace, as above. Sitting beside means another name, id, scheme owner and launchd label, with two apps on one `~/.dray`.
2. **Which update feed.** Today's feed and minisign key, which every installed Dray already trusts, or `rune-update`'s own (Ed25519, `.tar.zst`), which would need a key, a feed and a last Tauri release that moves people over. Built for today's.
3. **How it first reaches people.** On `beta.json` alone, or to everyone. A beta has no MSI, so those readers would wait for stable.
4. **Oldest macOS.** Kept at 11.0, today's. OpenCode ships the same Rune at 12.0; nobody has opened it on 11.
5. **Windows signing.** Unsigned today, so SmartScreen warns.
