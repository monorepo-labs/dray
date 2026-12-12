## TLDR for human

- Dray 0.38.1 (the /Applications release) measured on ADEMark's 12 headline tests, 2026-12-06, Claude Opus 5.5 on high effort.
- By ADEMark's own ranking rule it places 4th of 14. Its one "first" is A1, which was a warm-server relaunch, not a real cold start. Set A1 aside and it falls to about 10th.
- Biggest gaps: First word (3.16 s, last of 14), Idle CPU (the window repaints every frame), and memory under load.

---

# Dray on ADEMark

ADEMark (ademark.dev, github.com/zqkra/ademark @ `1623569`, METHODOLOGY v2.0) measured 15 ADEs on a cloud M5 Pro
macOS VM. This folder runs the same tests on Dray, using ADEMark's own instruments:

- **Measuring helper**: `bench/native` (`ademark-native`), built unchanged from that commit. It provides the echo
  timer, OCR, the `watch`, `lag` and `scroll` timers, and the 4 Hz `proc_pid_rusage` sampler. Every number below
  comes from it.
- **Replay server**: `bench/replay` (fixed 80 tok/s, 0 ms TTFB) and its sessions, with one patch,
  [replay-device-tag.patch](replay-device-tag.patch).
- **Prompts and project**: the arena repo, and the prompts typed byte for byte.

Their full harness (`bench/cli.ts`) needs a dedicated `ademark` macOS user, sudo, mitmproxy with a trusted cert and a
per-ADE adapter. It has no Dray adapter. So [run.ts](run.ts) drives Dray through the same helper calls, following
TESTS.md step by step.

## Results

Lower is better. ADEMark rows are copied from ademark.dev. The Dray column is medians from
[results/rows.jsonl](results/rows.jsonl). The rank uses ADEMark's site code
([rank.ts](rank.ts) → [results/rank-total.json](results/rank-total.json)).

| Test | Bare CLI | super.eng (1st) | Paseo | Zeron | T3 Code | **Dray** | Dray rank |
|---|---|---|---|---|---|---|---|
| Cold start (s) | 0.77 | 1.50 | 4.32 | 1.82 | 3.13 | **1.46**¹ | 1/15 first¹ |
| Relaunch (s) | 0.33 | 0.57 | 3.15 | 1.15 | 2.09 | **1.48** | 5/14 top third |
| New thread (ms) | 342 | 236 | 292 | 220 | 236 | **267** | 9/12 bottom third |
| First word (ms) | 266 | 287 | 626 | 248 | 1691 | **3160** | 14/14 bottom third |
| Typing lag (ms) | 83 | 70 | 45 | 47 | 365 | **67** | 5/14 top third |
| Long thread (ms) | 225 | 59 | 151 | 159 | 186 | **136** | 4/14 top third |
| At rest (MB) | 873 | 119 | 1286 | 791 | 1386 | **836**² | 5/15 top third |
| Idle CPU (%) | 0.38 | 0.16 | 0.87 | 0.32 | 3.2 | **40.5**³ | 16/16 bottom third |
| Under load (MB) | 1777 | 824 | 2205 | 1512 | 1786 | **3186**⁴ | 11/13 bottom third |
| Per thread (MB) | 22.5 | 6.8 | 12.5 | 3.8 | 25.6 | **18.9** | 9/14 middle third |
| Hello (tokens) | 72.7K | 34.5K | 19.5K | 34.8K | 48.3K | **62.5K** | 11/15 bottom third |
| Real prompt (tokens) | 155.0K | 111.5K | 67.0K | 109.2K | 132.8K | **155.7K** | 11/15 bottom third |

Overall, by ADEMark's order (tests led, then top thirds, then middle thirds): **4th of 14** (1 first, 4 top
third, 1 middle third). Without A1's first it is 0 / 4 / 1, about **10th of 14**.

1. **Cold start is a warm-server relaunch.** ADEMark kills every process the app has, boots out its launch
   agents and runs `sudo purge`. Here, Dray's launchd server runs the session that drove this benchmark, and sudo
   needs a password. So A1 quits the app, waits 10 s, gates on idle CPU and launches, with `dray --serve` still
   up and the disk cache warm. A scratch `dray --serve` boots in 24 ms (`serve-boot` rows), so the server adds
   little. The purge is what is missing. Read A1 as a lower bound. It is not comparable.
2. **At rest = app group 836 MB with 0 agents.** Dray stops an idle agent after 15 minutes, and A5 ran after
   that. Bare CLI's 873 MB holds 5 live agents. With 5 live Dray agents (one idle agent measured at 178 MB),
   the figure would be about 1,726 MB. App group alone: WebKit content 670 MB, app 42 MB, server 39 MB,
   Island 49 MB. ADEMark app-only for comparison: 98 to 1,520 MB.
3. **Idle CPU is inflated by this session.** After relaunch Dray restores the Developer bot's chat. This
   benchmark ran as a task there, so a working indicator was on screen. With an idle arena thread in front the
   figure was 23.6%. With the sidebar hidden it was 8.1%. All three rank in the bottom third. Every one of
   those states repaints the whole window about 25 to 32 times a second. See gap 2.
4. **Under load uses 10 agents**, like Bare CLI's 5 seeded + 5 streaming. Dray still held 13 idle agents from
   A3/A4, so the raw p95 was 4,633 MB with 18 agents. [a7norm.ts](a7norm.ts) re-sums the same samples with the 5
   streams and the 5 newest idle agents. App group p95 alone: 1,300 MB. ADEMark app-only: 173 to 3,766 MB.

The other numbers behind the table:

| Test | Runs |
|---|---|
| A1 | 1.44, 1.53, 1.46, 1.50, 1.46, 1.44 |
| A2 | 3.02, 5.10, 1.48, 1.41, 4.94, 1.46, 1.43, 1.52, 1.46, 1.47. In the 3 slow runs the composer area stayed blank about 4.2 s after the window appeared. Not seen again in 4 runs on video. |
| A3 | 273, 261, 275, 257, 254, 274 |
| A4 | 3183, 3249, 3142, 3155, 3159, 3161. About 3.10 s of each is before the request. |
| A8 | p50 52 ms, max 77 ms, 0 of 60 missed |
| A11 open | 149, 141, 136, 122, 124 |
| A11 scroll | 2 to 3 frame gaps over 33 ms |
| B1 | 60.7K, 62.5K, 65.0K |
| B3 | 154.2K, 155.7K, 159.5K |

## How each was measured

The arena is a copy of ADEMark's `arena/` at `~/arena/dray`, as a git repo, attached as a Dray project. Every
thread runs Opus 5.5 on high effort, in the composer's default mode (no worktree). The window is 1360×820 at
(80, 60), the largest size this 1440×900 screen fits at ADEMark's position; they used 1600×1000. Dray's
`.claude/settings.local.json` in the arena sets `ANTHROPIC_BASE_URL`. Pointed at the replay server, it covers
Track A. Pointed at [proxy.ts](proxy.ts), it covers Track B. Because it is a project setting, both the agent and
Dray's title call use it, and nothing global changes. Before every key or click, [front.sh](front.sh) brings Dray
to the front and checks it is frontmost. The helper also refuses to post to any other app.

- **A1 Cold start / A2 Relaunch**: `osascript` quit, the same Apple Event ADEMark sends, which skips Dray's quit
  dialog and leaves the server up. Then wait for the app to exit, then `ademark-native idle` (1 core, 2 s quiet).
  Then `echo --pid 0` with an `open` trigger, probing `ademarkqz` at 50 ms into the thread composer. Ready is the
  first OCR frame showing 2+ probe letters. The first read was 3 to 4 letters in every run (the limit is 18).
- **A3 New thread**: confirm the seeded marker `unchanged` is on screen, then `echo` with ⌘N as the trigger, Ready
  in the new-task composer, and the marker required absent on that frame and for 1 s after. Then send
  `replay:seed` untimed.
- **A4 First word**: ⌘N, type `replay:hi` untimed, then `watch` for `LEDGERMARK` with Enter as the trigger. The
  split into before-request and on-screen comes from the replay log.
- **A5 At rest / A6 Idle CPU**: relaunch. Sample in 30 s windows until the app group moves under 1 MB/min (6
  windows). Then 60 s at 4 Hz. RAM is `phys_footprint`. CPU is Δ(user+sys) of the app group over wall time.
- **A7 Under load**: five ⌘N threads sending `replay:stream-1..5` 2 s apart (5 s apart in practice), sampled
  180 s. Headline is p95 of app + agents.
- **A8 Typing lag**: a second 5-stream window, then `lag` with 60 probes at 250 ms into the front thread's
  composer.
- **A10 Per thread**: 15 more `replay:seed` threads through the UI, then 60 s at rest. Formula as ADEMark:
  (rest-20 1,120 MB − A5 836 MB) / 15.
- **A11 Long thread**: `replay:long-2000` built through the app (1,000 real Read calls, 7.5 min). Then a seed
  thread after it. Each rep: ⌘⇧↑ to the short thread (marker read), then `watch` for `THREAD-END` with ⌘⇧↓ as
  the trigger, then 20 wheel events.
- **B1 Hello / B3 Real prompt**: real API through the proxy. ⌘N, prompt, Enter, then wait until every request has
  ended and 30 s pass. Total = fresh input + cache write + cache read + output over every request in the window,
  title call included. That is ADEMark's `B1/total`. ADEMark captures with mitmproxy, which needs a trusted cert.
  The proxy sees every call the arena's `claude` processes make, which is everything Dray sends.

**Attribution.** These are ADEMark's sampler rules: the app bundle, responsible pid and parent chain. `claude`
subtrees are agents (Claude Code's binary here is `~/.local/share/claude/versions/2.1.337`, matched by path).
This Mac's server also runs the session driving the benchmark and other sessions, so an agent subtree counts only
when its root `claude` has its cwd in the arena (polled with `lsof` each second).

## Controls on this Mac

| What | Result |
|---|---|
| Plain `claude -p` in the arena, same user config, same proxy ([control.ts](control.ts)) | hi 36.8K, real prompt 124.6K |
| ADEMark's clean-account Bare CLI main thread for hi | 35.1K |
| `claude` spawn to first request, this config ([spawn.ts](spawn.ts)) | 2.57 s |
| `claude` spawn to first request, empty `CLAUDE_CONFIG_DIR` | 0.95 to 1.25 s |

This Mac's Claude config adds only about 1.7K tokens to the hi request. So Dray's token counts here are close to what a
clean account would show.

## The biggest gaps

1. **First word, 3.16 s, last of 14.** 3.10 s of it comes before the request leaves. Dray starts a new `claude`
   child on a thread's first send (`session.rs` `send_msg` → `Session::init` → `claude_code::init`). The CLI's
   own boot is 2.57 s with this Mac's config and about 1.1 s with an empty one. Dray adds about 0.5 s, all
   awaited in order before the spawn:
   - the send round trip
   - index reads and a whole-file rewrite of `sessions/index.json` (950 KB, 1,314 sessions)
   - a git branch list and `snapshot_tree`
   - the title spawn

   The leaders (88 to 180 ms before the request) already have an agent running. Likely fix: start a warm child
   when the new-task composer opens, and adopt it on send.
2. **Idle CPU, about 8 to 40% of a core.** With nothing happening, the capture marks the whole window dirty on
   every frame (25 to 32 fps). Two screenshots differ only by the caret. The busy process is WebKit's content
   process (31% of 40%), plus the GPU process and the app at about 4% each.
   - A working session's row runs `.shimmer-mask`/`.shimmer-text` (`App.css`). These are infinite animations of
     `mask-position`/`background-position`, which the compositor cannot run, so every frame is a full repaint
     of the vibrancy window. They kept running with the sidebar collapsed. Hiding the sidebar cut CPU from 23.6%
     to 8.1%, but the full-window repaint went on, so something else still animates.
   - The WebKit content footprint also grew while idle: 610 → 724 → 868 MB over about 5 minutes. That matches
     the retired-tile growth already tracked as DRA-159.

   Likely fix: compositor-only animation (transform/opacity), and pausing it when the row is off screen.
3. **Memory under load and tokens.**
   - Under load, the app group reaches 1,300 MB p95, almost all of it WebKit content (about 1,000 MB) while 5
     threads stream.
   - Each agent stays alive 15 minutes idle (`reap_idle`) at about 180 MB, so anything that opens many threads
     stacks them. That's 18 alive during A7.
   - On tokens, Dray's main thread is within 1 to 2K per request of plain `claude -p`. The difference is the
     title call: `title.rs` runs a full `claude -p --model haiku` (only tools denied). It loads Claude Code's whole
     system prompt and tool schemas, about 24.5K tokens per new thread, to write a 60-character title. That is
     ~40% of Hello. Likely fix: a bare system prompt with no tools for that call, or titling without a CLI turn.

## Other deviations

- **Machine**: Apple M1, 16 GB, macOS 27.2.1, on battery (40% at start), with the owner's normal background load (two
  GitHub runners, another worktree's dev server, Dray's own other sessions). ADEMark used an M5 Pro VM with
  gates. So speed numbers here are, if anything, harder for Dray.
- **Window**: native full screen was turned off for the run (the window capture misplaces full-screen frames),
  then turned back on at the end.
- **Replay patch**: Dray appends `[sent from Mac app]` to a prompt typed in the app. The replay server matches
  the first user message exactly, so the patch strips that tag before matching. Timing is untouched.
- **Streams**: the repo's `stream-1..5` are scripted stand-ins (`stand_in: true`), the same files the repo
  ships.
- **Runs**: A1 used 6 runs and A2 used 10 (the adaptive maximum). A5/A6/A7/A8/A10 used 1 each, as ADEMark's own
  rows do.

## Files

| File | What it does |
|---|---|
| `run.ts` | Track A and B runner |
| `rank.ts` | Medians and ranks |
| `a7norm.ts` | A7 with 10 agents |
| `control.ts`, `spawn.ts`, `serve-boot.sh` | Controls |
| `proxy.ts` | Token capture |
| `front.sh`, `activate.swift`, `ui.sh` | Bring Dray to the front, and drive the setup steps |
| `pixdiff.swift` | Repaint check |
| `settle.sh` | Cleanup |
| `setup.sh` | Fetches ADEMark at the pinned commit, patches and builds it, makes the arena |
| `wait-idle.sh`, `pause.sh` | Bounded waits |
| `ademark/results.json` | ADEMark's published v2 numbers |
| `results/` | Every row, helper receipts (gzipped frames files and sampler CSVs; the A2 videos are not kept), the replay request log and the token capture (usage only, no bodies). Home paths are written as `~` |

To reproduce:

1. Run `zsh setup.sh`.
2. Attach `~/arena/dray` in Dray.
3. Start the replay server (the command is at the top of `setup.sh`).
4. Seed 5 threads: `dray session new --no-worktree --project ~/arena/dray --title "seed N" replay:seed`, from
   outside any Dray session (`env -u DRAY_SESSION_ID`).
5. Run `bun run.ts <test>` for each of relaunch, cold, newthread, firstword, load, lag, scale, long, rest, hello and
   real. Track B needs [proxy.ts](proxy.ts) on 8788 and the arena's `ANTHROPIC_BASE_URL` pointed at it.
6. Run `bun a7norm.ts && bun rank.ts`.

The tests drive the Mac's keyboard and mouse, so nobody can use the Mac while they run.

### Idle rounds on a branch build

`idle`, `trend` and `working` in `run.ts` price an idle window, its WebKit memory over 5 minutes, and one session
streaming in a thread you are not looking at. [round.sh](round.sh) runs all three on a release-mode dev build:

1. In `apps/desktop`, `pnpm tauri dev --release` once, so `src-tauri/target/release/dray` exists with a dev URL baked
   in. Then serve the bundle under test with `vite build && vite preview --port 14420`.
2. `zsh devapp.sh start` launches that binary; `eval "$(zsh devenv.sh)"` points `run.ts` at it (`DRAY_APP`,
   `DRAY_BUNDLE`, `DRAY_ROOTS`). Its server is a child in `~/.dray-worktrees/<name>`, so seed and attach there
   (`DRAY_ENDPOINT=<that home>/dray.sock`).
3. `zsh round.sh <label>`. `python3 -I cpu-by-proc.py results/samples/<name>/samples.csv.gz` splits a sample by process.

For where the web view's memory goes while a reply streams:

- `zsh memtrack.sh <secs> [step]` prints WebKit's footprint split (Malloc, graphics) and the DOM's node count every step.
- `zsh bgstream.sh <secs>` streams a reply in a session started from the CLI, never opened; `zsh fgstream.sh <secs>`
  streams one on screen. Both send WebKit's low-memory signal (`notifyutil -p org.WebKit.lowMemory`) before and after,
  which tells garbage the collector never got to from memory something still holds.
