# packaging

What the Tauri app's bundle does here. Paths are under `apps/desktop/src-tauri` unless they say otherwise. Where this and the code disagree, the code is right. How this app does it is [packaging/README.md](../packaging/README.md).

**What it is.** `tauri.conf.json` with its `macos`, `linux` and `windows` files, `scripts/` (the CLI and Island beside the binary, the AppImage's repack), `windows/` (installer hooks, the login key), `main.rs`'s `--serve`, `launchd.rs`, and the bundling half of `release.yml`.

**Cases to match.**
- Name Dray, id `com.yogesh.dray`, version from `tauri.conf.json`. Binary `dray` on a Mac, `dray-app` elsewhere, since a `.deb` puts it on every PATH where `dray` is the CLI's.
- `dray-cli` beside the binary. The app copies it out at launch; a build without it installs nothing.
- Dray Island: `Contents/Helpers/Dray Island.app`, `dray-island` beside the binary elsewhere.
- `dray://` on all three. No file associations.
- Linux: `.deb` and AppImage, x86_64 and arm64, on glibc 2.35. An installed `.deb` updates by `dpkg -i`, so a new Depends is a broken update.
- The AppImage opens without FUSE 2, and nothing it starts inherits its mount or its environment.
- Mac: universal, 11.0 up, hardened runtime, microphone and speech and folder strings, the microphone entitlement.
- Windows: NSIS for this user alone, MSI on stable releases, no VC++ runtime asked for. The uninstaller takes the login key away.
- `--serve` runs the server from the app's own binary with no window, no Dock icon and no console.
- Mac: launchd's `com.yogesh.dray.server`, written at every launch. A changed job waits for an idle server, except one on another `DRAY_HOME`.
- Elsewhere: a child in a group of its own, which outlives the app. Windows' `Run` key starts it at login.
- One server to a home, by `serve.lock`.
- A server from another build is asked to end once idle, and the new one starts.
- Quit completely ends the server, its agents and what they started, and it stays ended.
- Updates are signed with minisign and named as [the README's table](../packaging/README.md#what-updates-needs) has them.

**Not done in Rune.**
- Installing an update: `updates`' own, with the steps written down.
- What the core gives an app's own server alone: [What it can't do yet](../packaging/README.md#what-it-cant-do-yet).
