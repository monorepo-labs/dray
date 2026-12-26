# Measuring the app against the React one

The same load, the same window, the same clicks, timed from outside. A server of its own holds 94 seeded chats, a long diff, and a bot with 80 hidden tasks, each behind a scripted [`claude`](claude) that calls no model. Nothing of the reader's own is read or written: the home is `~/.dray-bench`.

## Linux (X11)

```bash
node bench/unhook.mjs                                              # and again for main's worktree
cc -O2 -o ~/.dray-bench/xbench bench/xbench.c -lX11 -lXdamage -lXfixes -lXext -lXtst
cargo build --release --workspace                                  # this app
(cd <a worktree of main>/apps/desktop && pnpm tauri build --no-bundle)   # the React app

REACT=<that worktree>/apps/desktop/src-tauri/target/release/dray
RUNE=target/release/dray-rune

node bench/load.mjs start --server $REACT --busy 80
node bench/load.mjs rate                      # say this beside any number
node bench/run.mjs $REACT load                # then the same for $RUNE
node bench/load.mjs stop
```

Quit your own Dray first: only one can run at a time, and the bench's would hand over to it. One app at a time, back to back, and nothing else running: `uptime` below 1 before you start.

| Scene | Server | What it does |
|---|---|---|
| `load` | `--busy 80` | The bot's chat open: CPU over 12 s in front, covered, minimised, and memory |
| `soak` | `--busy 80` | Memory a minute for 15 minutes (`--minutes`), then CPU |
| `idle` | no busy | CPU and memory with nothing running |
| `start`, `cold` | no busy | Launch to the sidebar's final pixels. `cold` empties the disk cache first (needs sudo) |
| `chat` | no busy | A click on a chat of 3,960 events, to its final pixels |
| `switch` | no busy | Ten chats of 216 events, each opened for the first time, then the last six again, still held in memory |
| `type` | no busy | A key every 150 ms while a reply streams at 30 pieces a second: key to its letter |
| `scroll`, `diff` | no busy | 250 wheel notches, 16 ms apart, over the long chat and a diff of 12 files of 700 lines |

**What the numbers mean.** CPU is % of one core over every process the app started, the web page's too, never the server or the agents. `main` is the one thread that draws the page (React) or the window (Rune). Memory is PSS, so what processes share counts once. A frame is one X damage report, so frame times are what reached the screen, whichever engine drew it. `places.json` says where things are clicked; both apps are laid out alike, so one file does for both.

**The first `switch` leaves the bot's chat.** The header's branch and panel buttons fade in over 200 ms there, in both apps, and Rune draws its text once more at the end of it. The chat is up long before: read the median, and take the worst as that fade.

**A machine with no GPU draws in software.** `/dev/dri` with no `renderD*` node is one. Compare `main` and the covered and minimised rows there, and take frame times as how much each app repaints, not as what a reader sees.

## The browser stays out of it

Chromium costs more than either app, so there are two sets, never mixed:

1. **No page open in either app.** Every number above. The scripts look for Chromium's own helper processes (`--type=renderer` and the like) in the app before and after each reading, and stop if there is one. Those of other programs are counted and said, not added.
2. **The same page open in both**, [`page.html`](page.html), every Chromium process added to its app's numbers. `--browser` on `load`, `idle` or `soak` opens it in front with Ctrl+T, counts it, and closes it after. It fails if no Chromium came up.

Each app needs its browser built in for the second set. Use those builds for the first set too, so one binary gives both:

```bash
crates/pages/engine/build.sh ~/dray-engine                         # this app's Chromium
export OPENCODE_BROWSER_ENGINE_SOURCE=file://$HOME/dray-engine/index.json
export OPENCODE_BROWSER_ENGINE_TRUST=sha256:$(sha256sum ~/dray-engine/*.zst | cut -d' ' -f1)
cargo build --release --workspace                                  # it is baked in here
(cd <a worktree of main>/apps/desktop && pnpm tauri build --no-bundle --features cef)
```

Both fetch their Chromium the first time they run on a home, so open each once and wait before measuring.

## Mac

**Never point an installed Dray.app at the bench home.** A release build of either app keeps its server in launchd under one name for the whole Mac, so it would unload the real one and end every session on it. [`unhook.mjs`](unhook.mjs) takes that out of a checkout, and `mac.mjs` refuses a build that still has it. Never commit what it changes.

Needs Node 22+, Rust, pnpm and Xcode's command line tools. From the repo's root, on this branch:

```bash
# 1. This app
node apps/rune/bench/unhook.mjs
(cd apps/rune && cargo build --release --workspace)

# 2. The React app, from main, as plain files
git fetch origin main && mkdir bench-react && git archive origin/main | tar -x -C bench-react
cd bench-react && patch -p1 < ../apps/rune/bench/react-mac.patch      # 3 files. Anything it refuses: stop
pnpm install
(cd apps/desktop && pnpm tauri build --no-bundle --config '{"identifier":"com.yogesh.dray.bench"}')
# A name of its own: WebKit keeps an unbundled app's page storage under it, and "dray" is a dev build's
cp apps/desktop/src-tauri/target/release/dray apps/desktop/src-tauri/target/release/dray-react
cd ..

# 3. The load: 80 tasks at work, on a home of its own
cd apps/rune
mkdir -p ~/.dray-bench && swiftc -O bench/macwin.swift -o ~/.dray-bench/macwin
REACT=../../bench-react/apps/desktop/src-tauri/target/release/dray-react
RUNE=target/release/dray-rune
node bench/load.mjs start --server $REACT --busy 80
node bench/load.mjs rate             # about 440 events a second. Write it down
```

[`react-mac.patch`](react-mac.patch) makes the app's server its own child, as it is on Linux (the load's is already up, so none starts), and seeds the page's flags: no first-run pages, no snow, and no update of this Mac's own agents. `benchEnv` in [procs.mjs](procs.mjs) does the rest: both apps configure Dray Island at every launch, which is one process for the whole Mac, so the commands that reach it are stubs, and the vault's key stays out of the Keychain.

Plug the Mac in, run `caffeinate -d` in another terminal, quit whatever is busy, and wait for `uptime` below 2. The terminal needs Accessibility. Then, turn about, three times each, with hands off the Mac:

```bash
node bench/mac.mjs watch --minutes 60 &   # who is in front, to ~/.dray-bench/front.log
node bench/mac.mjs round $REACT      # opens it on the bot's chat: front, covered, minimised, close
node bench/mac.mjs round $RUNE
```

Once a newer release is out, the React app downloads it in the background: put `HTTPS_PROXY=http://127.0.0.1:9` before both commands. WindowServer's share moves between sittings, so compare it only within one.

Each reading lands in `~/.dray-bench/mac.jsonl`. One taken while something was building says `dropped` and is taken again. One taken while the keyboard or pointer was used says so too, and ends the run.

Then, once each: `open`, `place bot`, and `soak` (15 minutes). For idle: `node bench/load.mjs stop`, then `start` without `--busy`, and `node bench/mac.mjs idle` with each app. Finish with `node bench/load.mjs stop`, `rm -r bench-react`, and a `git checkout` of the files `unhook.mjs` named.

- `cpu` is % of one core and `mb` is what Activity Monitor shows, over the app and, for React, its WebKit processes, which `open` picks out as the ones that came up with it. Drawing also costs `WindowServer`, given apart as `windowServer`, and `others` is what the rest of the Mac spent meanwhile.
- Memory here is `phys_footprint`, not Linux's PSS: compare the two apps on one machine, never one app across two.
- `feel <binary>` times what a hand feels, off the screen's own frames, five times each, turn about, with nothing busy: launch to the sidebar's last change, a click on the 3,960-event "Long chat" to its last change, and a key every 150 ms while a reply streams. Lands in `~/.dray-bench/feel.jsonl`. One 60 Hz frame (17 ms) is as fine as it gets. Changes of 2/255 in colour or less are ignored: Rune's last one was 1/255, half a second after the chat was readable.
- `scroll <binary>` turns the wheel 250 notches, 16 ms apart, up and down the long chat and the long diff: frame times off the screen, how many came over 25 ms after the last, how many refreshes had none, and CPU. Lands in `~/.dray-bench/scroll.jsonl`.
- `round` and `idle` take `--browser`: `page.html` opens in front with Command T, is counted, and is closed after. The React app needs its helpers beside the binary, in `cef/Dray.app/Contents/Frameworks` (`scripts/cef-helpers.sh`), with Chromium's framework linked in, and `use-mock-keychain` on in `cef.rs`, or macOS asks for the Keychain.
- **Not measured on a Mac:** a launch with the disk cache emptied, which needs `sudo purge`. `run.mjs` and `xbench` need X11.
- Readings from an M1 MacBook Pro are in [results/](results). `dray-rune-ahead1` there is Rune with one frame queued for the screen in place of its default, by a patch not in this tree.
