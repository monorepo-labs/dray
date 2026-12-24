# Measuring the app against the React one

The same load, the same window, the same clicks, timed from outside. A server of its own holds 94 seeded chats, a long diff, and a bot with 80 hidden tasks, each behind a scripted [`claude`](claude) that calls no model. Nothing of the reader's own is read or written: the home is `~/.dray-bench`.

## Linux (X11)

```bash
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

One app at a time, back to back, and nothing else running: `uptime` below 1 before you start.

| Scene | Server | What it does |
|---|---|---|
| `load` | `--busy 80` | The bot's chat open: CPU over 12 s in front, covered, minimised, and memory |
| `soak` | `--busy 80` | Memory a minute for 15 minutes (`--minutes`), then CPU |
| `idle` | no busy | CPU and memory with nothing running |
| `start`, `cold` | no busy | Launch to the sidebar's final pixels. `cold` empties the disk cache first (needs sudo) |
| `chat` | no busy | A click on a chat of 3,960 events, to its final pixels |
| `switch` | no busy | Ten chats of 216 events, each opened for the first time, then again |
| `type` | no busy | A key every 70 ms while a reply streams at 30 pieces a second: key to its letter |
| `scroll`, `diff` | no busy | 250 wheel notches, 16 ms apart, over the long chat and a diff of 12 files of 700 lines |

**What the numbers mean.** CPU is % of one core over every process the app started, the web page's too, never the server or the agents. `main` is the one thread that draws the page (React) or the window (Rune). Memory is PSS, so what processes share counts once. A frame is one X damage report, so frame times are what reached the screen, whichever engine drew it. `places.json` says where things are clicked; both apps are laid out alike, so one file does for both.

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

**Never point an installed Dray.app at the bench home.** A release build keeps its server in launchd under one name for the whole Mac, so it would unload the real one and end every session on it. The build below has that taken out, and `mac.mjs` refuses one that has not.

Needs Node 22+, Rust, pnpm and Xcode's command line tools. From the repo's root, on this branch:

```bash
# 1. This app
(cd apps/rune && cargo build --release --workspace)

# 2. The React app, from main, in a worktree of its own
git fetch origin main && git worktree add --detach ../dray-react origin/main
cd ../dray-react && pnpm install
sed -i '' -e 's/crate::is_dev() || cfg!(not(target_os = "macos"))/true/' \
          -e 's/"com.yogesh.dray.server"/"com.yogesh.dray.bench.server"/' apps/desktop/src-tauri/src/launchd.rs
git diff --stat                      # launchd.rs, 2 lines. Anything else: stop
(cd apps/desktop && pnpm tauri build --no-bundle --config '{"identifier":"com.yogesh.dray.bench"}')
cd -

# 3. The load: 80 tasks at work, on a home of its own
cd apps/rune
REACT=../../../dray-react/apps/desktop/src-tauri/target/release/dray
RUNE=target/release/dray-rune
node bench/load.mjs start --server $REACT --busy 80
node bench/load.mjs rate             # about 440 events a second. Write it down
```

The first line makes the app's server its own child, as it is on Linux; the load's server is already up, so none starts.

Plug the Mac in, run `caffeinate -d` in another terminal, quit Safari and whatever else is busy, and wait for `uptime` below 2. Then for `$REACT`, and again for `$RUNE`, three times each and turn about:

```bash
node bench/mac.mjs open $REACT       # the first time, click past the welcome and skip signing in
# Click "Bench Bot" in the sidebar. Leave the window its opening size, in front, and wait 10 s
node bench/mac.mjs cost front
# Cover it whole with another app's window that shows nothing moving, wait 5 s
node bench/mac.mjs cost covered
# Uncover it, Cmd+M, wait 5 s
node bench/mac.mjs cost minimised
node bench/mac.mjs close
```

Then, once each, with the bot's chat open and in front, `node bench/mac.mjs soak` (15 minutes). For idle: `node bench/load.mjs stop`, then `start` without `--busy`, open "Open task 1" and `cost idle`. Finish with `node bench/load.mjs stop` and `git worktree remove --force ../dray-react`.

- `cpu` is % of one core and `mb` is what Activity Monitor shows, over the app and, for React, its WebKit processes, which `open` picks out as the ones that came up with it. Drawing also costs `WindowServer`, which neither number holds.
- Memory here is `phys_footprint`, not Linux's PSS: compare the two apps on one machine, never one app across two.
- React's flags can't be seeded on a Mac. If it draws snow (24 December on), turn Holiday mode off in Settings first; this app has it off.
- **Not measured on a Mac:** launch, key to letter, and frame times. `run.mjs` and `xbench` need X11.
