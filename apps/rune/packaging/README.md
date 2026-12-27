# Packaging

The Rune app as something a reader installs, on each system the Tauri app ships to: a `.deb` and an AppImage for Linux (x86_64, arm64), a universal `.app` in a `.dmg`, and an NSIS installer and an MSI for Windows (x86_64).

It takes the place of the Tauri app and does not sit beside it: the same name, id (`com.yogesh.dray`), file names and binary names, all read from `apps/desktop/src-tauri/tauri.conf.json` or copied from it. Its [version](#versions) is its own. **Nothing here publishes.** [release-rune.yml](../../../.github/workflows/release-rune.yml) builds with it, and only [its tag](#a-release) puts anything out.

| | |
|---|---|
| `linux/build.sh [out]` | Both Linux packages, for this machine's arch. Needs Docker and node. |
| `cache.sh` | What a release takes from GitHub's cache ([below](#a-release)). |
| `linux/smoke.sh <out> deb\|appimage\|upgrade` | Installs and opens them in a clean container. |
| `bundle/build.sh` | The Mac or Windows ones, on a Mac or Windows. |
| `licences.mjs <triple>` | Every notice the build owes, as one text. |
| `server/` | The crate that keeps a server running for an installed app. |
| `updater/` | The crate that finds, checks and installs an update. |

**What has been run**: every package, installed and opened on a clean machine by [release-rune.yml](../../../.github/workflows/release-rune.yml). Updated out of the shipped app, into the version after and back to it: the Mac app on arm64, and the Linux x86_64 `.deb` and AppImage. **What has not**: an update on Windows or on Linux arm64, anything on an Intel Mac, and the MSI, which no beta has.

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
- **WebKitGTK, and GStreamer in the AppImage.** The app plays video through the system's GStreamer; a desktop with none shows no video. The `.deb` depends on it, and on WebKitGTK, which only the stable app opens: a reader who leaves Beta gets that by `dpkg -i`.

## How each is made

**Linux** is `dpkg-deb` and `mksquashfs` over one folder, compiled on Ubuntu 22.04 so the binary asks for no newer glibc than today's. The `.deb`'s Depends name only what today's already brings in: an installed Dray updates itself with `dpkg -i`, which fetches nothing. The desktop entry's `StartupWMClass` is `dray-rune`, the class Rune's window carries.

**The browser's sandbox on Ubuntu 23.10 and later** takes an AppArmor profile, `dray-browser`, which the `.deb` alone brings ([linux/deb](linux/deb)). It goes by the path the app puts the engine at, under `~/.dray/pages/`. An engine anywhere else, as under another `DRAY_HOME`, runs without the sandbox, as it does from the AppImage.

- The package holds it in `/usr/share/dray`, and `postinst` copies it to `/etc/apparmor.d` only where AppArmor is on and can read it. Ubuntu 22.04's can't, and needs none. A trigger runs it again when 22.04 is upgraded to 24.04.
- `postrm` takes it away with the package, and when the stable app (0.x) goes over this one. Any other version replaces it in place, so a running engine keeps it.
- That path is in the reader's own home, where the profiles Chrome and VS Code bring name one only root can write. So a program already running as the reader could put itself there and get the namespaces Ubuntu keeps back. It gains no root and no files by it. The other ways are an engine installed by root, or Chromium with no sandbox.
- `engine-stderr.log` in the engine's own folder says `sandbox: on (userns)`.
- [smoke.sh](linux/smoke.sh) runs on a container, which has no AppArmor of its own. Check a change to these on a 24.04 machine.

**Mac and Windows** go through Tauri's own bundler, which takes any binary and a config. Same `.app` layout, `.dmg`, installer, upgrade code, uninstaller and update archives as today, and the same variables for signing. `rune bundle` was the other choice: it packs one binary, writes no Depends and signs with `--deep`.

The usage strings (microphone, Bluetooth, camera, location) and entitlements are the Tauri app's own files, by path. `disable-library-validation` is there for a Chromium loaded into the app, which this one never does; try without it on a Mac.

**Build-time variables**, the ones a release passes: `POSTHOG_KEY`, `POSTHOG_HOST`, and for the browser `OPENCODE_BROWSER_ENGINE_SOURCE`, `OPENCODE_BROWSER_ENGINE_TRUST`. Each script says which are unset. `DRAY_CLI_VERSION` must stay unset.

## Signing

Nothing is decided here. What each step needs, all by environment and none of it in the repo:

| What | Certificate or key | Id | Step | Unset |
|---|---|---|---|---|
| Mac `.app`, its CLI, the `.dmg` | Developer ID Application, in the keychain (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`) | `APPLE_SIGNING_IDENTITY`, `com.yogesh.dray` | `bundle/build.sh`: the bundler runs `codesign`, inside out, with the hardened runtime | ad hoc |
| Dray Island in it | the same | its own id, from `apps/island/project.yml` | `apps/island/build.sh`, before the bundler, which signs nothing it only copies | ad hoc |
| Notarizing | an Apple ID with an app password (`APPLE_ID`, `APPLE_PASSWORD`) | `APPLE_TEAM_ID` | the bundler, then stapled | skipped |
| Windows `.exe`s, installers, uninstaller | none today; an Authenticode certificate or a signing service | none | `WINDOWS_SIGN_COMMAND`, with `%1` for the file. A release refuses it for now: Windows is packed before the tag, with no key | unsigned, as today |
| Every update file | Dray's minisign key (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) | the public half in `bundle/tauri.conf.json` and in every installed Dray | the bundler on Mac; `tauri signer sign --app-version <version> <file>` for the rest, as this app takes no signature that names no version | no update can be offered |
| Linux packages | nothing else, as today | | | |
| The browser's engine | the same Developer ID, and the same Apple ID to notarize it. Windows' and Linux' are unsigned: each app takes one archive, by its SHA-256 | `com.yogesh.dray.browser-engine` | [its own README](../crates/pages/engine/README.md), apart from these | the browser says it has no engine |

macOS ties permissions to the certificate and the id, so a reader keeps microphone and folder access only if both stay as they are.

## From the Tauri app to this one

The packages are built so the reader's next update is this app. Nothing is moved: `~/.dray` is the same folder, read by the same core.

1. **The files.** The same id and names replace the old app where it is: `/Applications/Dray.app`, the `dray` package, the AppImage's own file, `%LOCALAPPDATA%\Dray`. On Windows the NSIS installer writes over the old folder, so an unused `dray-helper.exe` stays in it, past an uninstall too.
2. **The server.** One home has one server, held by `serve.lock`. The old app's is still running, from the old binary. The new app attaches to it, sees by `serve-port` that it was started from another build, and asks it to `restart_when_idle`. It ends once no turn runs, so no agent is cut off, and the new app starts its own.
3. **The Mac's launchd job** is the same label, file and text to the byte (a test holds them equal), so launchd starts the new binary by itself. Windows' `Run` key likewise.
4. **Settings** kept in the old app's web view come over on the first launch, from a copy ([port/carry.md](../port/carry.md)). The old app's own are left as they are.
5. **Going back** is the same road the other way: [Leaving Beta](#leaving-beta).

Running both at once on one home (this `.dmg` opened from Downloads, say) is safe: they share the one server, and each asks for its own build at most once a launch, so they cannot take turns restarting it.

## The server

`server/` is what the Tauri app's `main.rs` and `launchd.rs` do. Run with `--serve`, the binary is the server, with no window. Otherwise, in a release build alone, it keeps one on this home: launchd's job on a Mac, a child that outlives the app elsewhere, and on Windows a `Run` key too.

### What it can't do yet

The core knows an app's own server from a `dray-serve` by its `desktop` feature, which brings Tauri with it. Built without, this server is told apart in two ways. `run_beside_app` starts it, which `serve::beside_app()` answers for as it runs. And two features of their own are on: `keyring`, so it opens the vault today's app made, and `dray-bot`, so a new home starts with one. The rest needs the core to ask `beside_app()` too.

- It updates this machine's agents by itself, where today the app does.

**It listens twice.** The listener in `serve-port` is for this machine alone: a client there may be the app, which the server asks things of, or Dray Island, which is given the other machines' addresses and tokens. Remote access has one of its own that takes nobody for either (`remote_access::own_listener`), as `run_mac` has it. Never front the first with it. It takes no forwarded client.

**Dray Island** gets those machines, and dictates, through the app: the server passes both questions on. On Linux and Windows the island shows this computer's tasks alone, with today's app as with this one.

## Versions

`apps/rune/VERSION` is this app's, and nothing else reads as it. The Tauri app goes on being `0.x` in `tauri.conf.json`, and this one is `1.0.0-beta.N`: above every stable release that can still ship, so none of them pulls a Beta reader back. **Raise it right after a release goes out**: it is compiled in, so what is built from then on must already carry the next one. Putting it in while packing would mean patching the binaries on every system.

What's New reads one changelog, `apps/desktop/CHANGELOG.md` on `main`, for both apps. Give a beta its own section there, `## 1.0.0-beta.N · <date> · notify`, merged before the tag: only a reader on Beta sees it, and drayhq.com/changelog leaves it out. A card shows the section's first three titles. What `main` brought in goes on being announced from the Tauri app's sections, on the launch after when both have a card.

## A release

[release-rune.yml](../../../.github/workflows/release-rune.yml) builds, signs and notarizes all of it. The Tauri app's `release.yml` knows nothing of it, and goes on as it is.

**To try one**, run it by hand. It publishes nothing and leaves the files as artifacts: `app-mac` has the `.dmg`.

```bash
gh workflow run release-rune.yml --ref <branch> -f systems=mac
```

`systems` is `mac`, `linux`, `windows` or `all`. `engine_run=<run id>` takes the browser's engines from an earlier run, which saves half an hour of a Mac. `version=1.0.0-beta.2` builds the app as another version, to try one update into the next.

`mac_try=<run id>` takes that run's Mac app and, on one of GitHub's Macs, has the Beta that is out update into it with a page open; then the shipped Tauri app into it, it into the version after, and that back to Stable ([mac.sh](bundle/try/mac.sh)). It checks which browser engine runs before and after, so that run must have built its own where the engine's number is new.

**Compiled before the tag.** [build-rune.yml](../../../.github/workflows/build-rune.yml) makes the app for every system on each push that changes it, on this app's branch and `main`, with no key in reach: the Mac's binaries, and Linux' and Windows' packages, installed and opened. They are kept 7 days, and a newer push stops an older build. A release then signs, notarizes, checks and publishes.

- It takes only what a push run of that workflow made of the tag's own commit, on one of those two branches, and only by the SHA-256 GitHub recorded (`built` and `take` in [rune-release.sh](../../../.github/scripts/rune-release.sh)).
- A build still going is waited for, but a newer push to the branch still stops it. With none, a failed one, or a browser engine not out yet, the release compiles it all itself, by the same [rune-compile.yml](../../../.github/workflows/rune-compile.yml), and takes about 45 minutes.
- **Macs are the part we don't control.** GitHub tries for one every 5 minutes and drops the job after 15, so each is asked for several times ([rune-mac-claim](../../../.github/actions/rune-mac-claim/action.yml)). A run can end red over one that never came: *whole* says whether a build is good, and *publish* whether a release is out.

**What a build compiles.** Every crate of ours, each time, and the eight of Rune's and OpenCode's that sit on one we patch. The rest come from GitHub's cache. [warm-rune-cache.yml](../../../.github/workflows/warm-rune-cache.yml) fills it, by the same scripts, from a run on `main`, since a tag can read what `main` saved and nothing any other branch did. It runs when the crates we take change, and once a day. [cache.sh](cache.sh) says what is kept and what a key is made of.

- An entry that is missing or old costs minutes and nothing else.
- **Delete the `rune-*` entries before a release that changes `MACOSX_DEPLOYMENT_TARGET`**, or that drops a crate found to be bad. Cargo does not see the first change, and the last entry serves until a new one is there.
- A build right after the crates changed takes the last entry and compiles the difference.
- Nothing is kept that ships as it is: no crate of ours, and none of the browser's engine, whose scripts check Chromium's sum only as they fetch it.
- To build one from nothing, delete the `rune-*` entries first (`gh cache list --key rune-`).

**To publish one**, push the tag `rune-v<version>`, `VERSION`'s own, on a commit whose *Build Rune* has its *whole* job green. It must be one `main` or this app's branch has: any other is refused. Never a `v*` tag, which releases the Tauri app. A second tag waits for the first. Once every system has passed, and not before:

1. The engine goes to `browser-engine/<its version>/` on R2, unless that number is out already. Nothing there is ever replaced, and a different engine under that number stops the release: an app knows its engine by its sum.
2. The app goes to `rune-v<version>/`, and to a GitHub prerelease.
3. `beta.json` offers it. `stable.json` is never written here.

A stable release of the Tauri app tries to put itself in `beta.json` too, but only moves it forward, and `1.0.0-beta.N` is ahead. So from the first release here, **Beta readers get no more Tauri betas**, and no stable fixes either until this app has them.

If `publish` fails, run that job again by itself. Running everything again is refused: the files are cached for a year, and new ones would not match their signatures.

**To withdraw a bad one**, revert its commit on the `updates` branch, `release rune-v<version>`. `beta.json` then offers what it did before, within minutes, and nobody else is offered the bad one.

- Whoever already runs it stays on it: no app goes back to a lower version by itself. Publish a fixed one under the next number, or have them turn Beta updates off, which brings the stable app back.
- Whoever fetched it and has not restarted can still install it.
- Leave its files, its tag and its number alone. The files are cached for a year, so a number is never used twice.

## Updates

`updater/` answers `check_update` and `install_update`, which Tauri's updater plugin does for today's app. It reads the same feed, `https://monorepo-labs.github.io/dray/stable.json` or `beta.json`, and takes only a file signed with the minisign key above for the very version offered.

| Key in the feed | File | How it is swapped in |
|---|---|---|
| `darwin-aarch64[-app]`, `darwin-x86_64[-app]` | `Dray.app.tar.gz` | Unpacked on the app's own volume and traded with the `.app` in one step. Asks for a password where the reader may not write there. |
| `linux-<arch>`, `linux-<arch>-appimage` | the `.AppImage` | Written beside `$APPIMAGE` and renamed over it. |
| `linux-<arch>-deb` | the `.deb` | `pkexec dpkg -i`, then a password asked for by `zenity` or `kdialog`, then `sudo`. |
| `windows-x86_64-nsis` | `Dray_<version>_x64-setup.exe` | The server is stopped, it runs with `/P /UPDATE /R` and the app ends. It opens the new one. |
| `windows-x86_64-msi` | `Dray_<version>_x64_en-US.msi` | The same, by `msiexec /i <file> /passive /promptrestart AUTOLAUNCHAPP=True`. No MSI on a beta: no entry, so no update. |

- **Which one am I.** `Kind::here`: the AppImage's own variable; else a binary under `/usr` is the `.deb`; on Windows an `uninstall.exe` beside it is NSIS, else the MSI. The Tauri app reads a mark the bundler writes in its binary; this one has none, which is why the bundler is run with `--no-binary-patching`.
- **A fetched release waits in `<home>/updates`**, and is checked again as it is installed. Quitting without restarting loses nothing: the next launch offers it and fetches nothing.
- **Off Windows a small shell waits for the app to end** before it opens the new one, 30 seconds at most. A second copy that finds the first still open hands over to it and quits.
- **Nothing for the server**, bar the two cases that stop it: it restarts by step 2 above.
- **A debug build** looks and fetches, from `DRAY_RELEASE_MANIFESTS` where set, and never installs.

### Leaving Beta

A reader who turns Beta updates off is offered the newest stable release, though its number is lower, and gets the Tauri app back in this one's place. Their `~/.dray` is untouched, and that app's settings are as they left them. Three things are seen to first, or it would not last:

1. **That app is told it is on Stable** (`ui_carry::back_on_stable`). It last heard Beta, in its own web view's store, and would offer this app again at once. This is the only thing ever written there.
2. **This app's server is asked to end**, which it does once no turn runs. Today's app takes it for a `dray-serve`, and would leave it running.
3. **This app forgets the choice.** A beta build with none is on Beta (`settle_channel`), so a reader who comes back is not offered Stable at once.

## What was chosen

1. **It replaces today's app**, and does not sit beside it.
2. **Today's feed and minisign key**, which every installed Dray already trusts, and not `rune-update`'s own.
3. **On `beta.json` alone.** A beta has no MSI, so those readers wait for stable.
4. **Oldest macOS** stays 11.0. OpenCode ships the same Rune at 12.0; nobody has opened it on 11. The browser's engine wants 13.
5. **Windows** stays unsigned, so SmartScreen warns, as today.
