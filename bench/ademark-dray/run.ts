// ADEMark Track A and B for the released Dray app, driven through ADEMark's own native helper and replay server.
// Procedures follow ADEMark TESTS.md v2 (github.com/zqkra/ademark @ 1623569); README.md here lists every deviation.
//
//   bun run.ts <test> [reps]     tests: relaunch cold newthread firstword rest load scale long
// Each run appends rows to results/rows.jsonl and keeps the helper's receipts under results/<test>/.
import { spawnSync } from "node:child_process";
import { appendFileSync, mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";

const HERE = import.meta.dir;
const N = "/tmp/ademark-src/repo/bench/native/bin/ademark-native";
const REPLAY = "http://127.0.0.1:8787";
const REPLAY_LOG = "/tmp/ademark-run/replay.jsonl";
const ARENA = `${process.env.HOME}/arena/dray`;
const OUT = `${HERE}/results`;
mkdirSync(OUT, { recursive: true });

// Calibration, window points (window 1360x820 at 80,60). Read off screenshots of Dray 0.38.1.
const CAL = {
  threadComposer: "330,712,680,44", // composer of a thread with messages
  newComposer: "310,240,760,44", // the new-task page's composer
  threadRect: "320,40,780,640", // transcript above the composer
  contentRect: "60,40,1290,650",
};

const sleep = (ms: number) => Bun.sleepSync(ms);
function run(cmd: string[], timeoutMs = 600_000) {
  const r = spawnSync(cmd[0]!, cmd.slice(1), { encoding: "utf8", timeout: timeoutMs });
  return { code: r.status ?? -1, out: (r.stdout ?? "").trim(), err: (r.stderr ?? "").trim() };
}
function native(args: string[], timeoutMs = 600_000): any {
  const r = run([N, ...args], timeoutMs);
  try {
    return JSON.parse(r.out.split("\n").pop()!);
  } catch {
    return { error: "no_json", message: r.out + r.err };
  }
}
/** Bring Dray to the front and confirm it; every key or click goes through this first. */
function front(): number {
  const r = run(["zsh", `${HERE}/front.sh`]);
  if (r.code !== 0) throw new Error(`front failed: ${r.err}`);
  return Number(r.out);
}
// pgrep -f misses the server's args on this macOS, so read ps.
const psArgs = () => run(["ps", "-axo", "pid=,args="]).out.split("\n").map((l) => l.trim().match(/^(\d+) (.*)$/)!).filter(Boolean);
// DRAY_APP: the app's args as `ps` prints them. DRAY_BUNDLE: the path its processes run from. The defaults are the
// installed app; a dev build is DRAY_APP=target/release/dray DRAY_BUNDLE=<src-tauri>/target/release.
const APP = process.env.DRAY_APP ?? "/Applications/Dray.app/Contents/MacOS/dray";
const BUNDLE = process.env.DRAY_BUNDLE ?? "/Applications/Dray.app";
const appPid = () => Number(psArgs().find((m) => m[2] === APP)?.[1] ?? 0);
const serverPid = () => Number(psArgs().find((m) => m[2]!.startsWith(BUNDLE) && m[2]!.endsWith("dray --serve"))?.[1] ?? 0);
const combo = (c: string) => native(["keys", "--pid", String(front()), "--combo", c]);
const type = (t: string) => native(["keys", "--pid", String(front()), "--text", t]);
const enter = () => native(["keys", "--pid", String(front()), "--enter"]);
const stats = async () => (await fetch(`${REPLAY}/_ademark/stats`)).json() as Promise<any>;
const median = (xs: number[]) => {
  const s = [...xs].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  return s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2;
};
const pct = (xs: number[], p: number) => {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.ceil(p * s.length) - 1)]!;
};
function row(test: string, variant: string, rep: number, value: number | null, extra: Record<string, unknown> = {}) {
  const r = { t: new Date().toISOString(), test, variant, rep, value, ...extra };
  appendFileSync(`${OUT}/rows.jsonl`, JSON.stringify(r) + "\n");
  console.log(JSON.stringify(r));
}
function dir(test: string, rep: number | string) {
  const d = `${OUT}/${test}/${rep}`;
  mkdirSync(d, { recursive: true });
  return d;
}
/** Wait for the replay server to have answered `n` more requests of `session` than `before`, then for the turn to end. */
async function waitReplay(session: string, before: number, n = 1, capMs = 60_000) {
  const end = Date.now() + capMs;
  while (Date.now() < end) {
    const s = await stats();
    if ((s.by_session[session] ?? 0) >= before + n) return true;
    sleep(200);
  }
  return false;
}
/** First-read check of TESTS.md §1.3: probe letters on the Ready frame, at most 18. */
function firstReadChars(framesPath: string, readyNs: number | null): number | null {
  if (readyNs === null || !existsSync(framesPath)) return null;
  const f = JSON.parse(readFileSync(framesPath, "utf8"));
  const fr = f.frames.find((x: any) => x.t_ns === readyNs) ?? f.frames.find((x: any) => x.t_ns >= readyNs);
  if (!fr?.ocr) return null;
  const letters = fr.ocr.join("").toLowerCase().replace(/[^a-z]/g, "");
  const m = letters.match(/(?:[ademarkqz]){2,}/g) ?? [];
  return Math.max(0, ...m.map((s: string) => s.length));
}

// ---------- A1 / A2: launch to typing ----------
function quitDray(): boolean {
  run(["osascript", "-e", 'tell application id "com.yogesh.dray" to quit'], 60_000);
  for (let i = 0; i < 450; i++) {
    if (!appPid()) return true;
    sleep(100);
  }
  return false;
}
async function launch(test: "A1" | "A2", reps: number) {
  for (let rep = START; rep < START + reps; rep++) {
    const d = dir(test, rep);
    const server = serverPid();
    if (!quitDray()) { row(test, test === "A1" ? "cold" : "relaunch", rep, null, { invalid: "quit failed: the app is still running after 45 s" }); continue; }
    if (serverPid() !== server) throw new Error("the background server changed: stop, this session lives there");
    if (test === "A1") sleep(10_000); // ADEMark waits 10 s after `sudo purge`; no sudo here, see README
    const idle = native(["idle", "--cpu-cores", "1.0", "--quiet-ms", "2000", "--cap-s", "60"]);
    writeFileSync(`${d}/triggers.json`, JSON.stringify([{ kind: "open", bundleId: "com.yogesh.dray" }]));
    const r = native(["echo", "--pid", "0", "--triggers", `${d}/triggers.json`, "--region", CAL.threadComposer,
      "--probe", "ademarkqz", "--interval-ms", "50", "--timeout-s", "60", "--frames", `${d}/frames.json`, "--settle-cap-s", "5",
      "--video", `${d}/video.mov`]);
    const first = firstReadChars(`${d}/frames.json`, r.ready_ns ?? null);
    const bad = r.error ? r.error : r.timed_out ? "timed_out" : first !== null && first > 18 ? `late first read ${first}` : null;
    row(test, test === "A1" ? "cold" : "relaunch", rep, bad ? null : r.ready_ms / 1000, { unit: "s", invalid: bad, idle, settled_ms: r.settled_ms, first_read_chars: first, server_pid: server });
    sleep(3000);
  }
}

// ---------- A3: new thread ----------
async function newThread(reps: number) {
  for (let rep = 1; rep <= reps; rep++) {
    const d = dir("A3", rep);
    const pid = front();
    const marker = native(["watch", "--pid", String(pid), "--texts", '["unchanged"]', "--nearly", "--region", CAL.threadRect,
      "--triggers", "[]", "--timeout-s", "2", "--frames", `${d}/frames-old-thread.json`]);
    if (marker.timed_out || marker.error) { row("A3", "default-mode", rep, null, { invalid: "seeded marker not on screen before the action", marker }); continue; }
    writeFileSync(`${d}/triggers.json`, JSON.stringify([{ kind: "keys", combo: "cmd+n" }]));
    const r = native(["echo", "--pid", String(front()), "--triggers", `${d}/triggers.json`, "--region", CAL.newComposer,
      "--probe", "ademarkqz", "--interval-ms", "50", "--timeout-s", "30", "--frames", `${d}/frames.json`,
      "--absent", "unchanged", "--absent-region", CAL.threadRect, "--absent-also", "repository is unchanged", "--settle-cap-s", "5"]);
    const after = native(["watch", "--pid", String(front()), "--texts", '["unchanged"]', "--nearly", "--region", CAL.threadRect,
      "--triggers", "[]", "--timeout-s", "1", "--frames", `${d}/frames-after-ready.json`]);
    const first = firstReadChars(`${d}/frames.json`, r.ready_ns ?? null);
    const bad = r.error ? r.error : r.timed_out ? "timed_out" : !r.absent_checked ? "marker not checked on the Ready frame"
      : !after.timed_out ? "the old thread was still on screen after Ready" : first !== null && first > 18 ? `late first read ${first}` : null;
    row("A3", "default-mode", rep, bad ? null : r.ready_ms, { unit: "ms", invalid: bad, first_read_chars: first });
    // Step 5, untimed: seed the new thread so the next repetition starts in a seeded thread.
    const before = (await stats()).by_session.seed ?? 0;
    sleep(300);
    type("replay:seed");
    sleep(200);
    enter();
    await waitReplay("seed", before);
    sleep(2500);
  }
}

// ---------- A4: first word ----------
function replayLogSince(tNs: number, session: string): number | null {
  const lines = readFileSync(REPLAY_LOG, "utf8").trim().split("\n");
  for (const l of lines) {
    const j = JSON.parse(l);
    if (j.t_ns >= tNs && j.session === session) return j.t_ns;
  }
  return null;
}
async function firstWord(reps: number) {
  for (let rep = 1; rep <= reps; rep++) {
    const d = dir("A4", rep);
    combo("cmd+n");
    sleep(1500);
    type("replay:hi");
    sleep(800);
    writeFileSync(`${d}/triggers.json`, JSON.stringify([{ kind: "enter" }]));
    const r = native(["watch", "--pid", String(front()), "--text", "LEDGERMARK", "--region", CAL.contentRect,
      "--triggers", `${d}/triggers.json`, "--timeout-s", "30", "--frames", `${d}/frames.json`]);
    const tReq = r.t0_ns ? replayLogSince(r.t0_ns, "hi") : null;
    const bad = r.error ? r.error : r.timed_out ? "timed_out" : tReq === null ? "no request in the replay log" : null;
    row("A4", "total", rep, bad ? null : r.ms, { unit: "ms", invalid: bad,
      before_request_ms: tReq && r.t0_ns ? (tReq - r.t0_ns) / 1e6 : null,
      on_screen_ms: tReq && r.seen_ns ? (r.seen_ns - tReq) / 1e6 : null });
    sleep(3000);
  }
}

// ---------- Sampling (A5, A6, A7, A10) ----------
// ADEMark's sampler with Dray's bundle; its `agents` group is every `claude` subtree. This Mac's server also runs the
// session that drives this benchmark and the owner's other sessions, so agent subtrees count only when rooted in a
// `claude` whose cwd is the arena (title generation included). Every other agent subtree is left out of every sum.
// DRAY_ROOTS: extra pids to attribute, for a dev build whose WebKit processes name another process as responsible.
const RULES = { rootPids: (process.env.DRAY_ROOTS ?? "").split(",").filter(Boolean).map(Number), bundlePaths: [BUNDLE], vendorDirs: [], agentExecutables: ["claude", `${process.env.HOME}/.local/share/claude/versions`], excludeNames: [] };
function cwdOfClaudes(): Map<number, string> {
  const pids = run(["ps", "-axo", "pid=,comm="]).out.split("\n").map((l) => l.trim().split(/\s+/, 2))
    .filter(([, c]) => c && (c.includes("claude/versions") || c.endsWith("/claude"))).map(([p]) => p);
  if (pids.length === 0) return new Map();
  const out = run(["lsof", "-a", "-d", "cwd", "-p", pids.join(","), "-Fpn"]).out.split("\n");
  const m = new Map<number, string>();
  let pid = 0;
  for (const l of out) {
    if (l.startsWith("p")) pid = Number(l.slice(1));
    else if (l.startsWith("n")) m.set(pid, l.slice(1));
  }
  return m;
}
interface Summary { ticks: number; app_median_mb: number; app_p95_mb: number; agents_median_mb: number; agents_p95_mb: number;
  total_median_mb: number; total_p95_mb: number; app_cpu_pct: number; agent_count_median: number; main_median_mb: number;
  server_median_mb: number; island_median_mb: number; webkit_median_mb: number; app_peak_mb: number; per_agent_p95_mb: number }
async function sample(name: string, seconds: number): Promise<Summary> {
  const d = dir("samples", name);
  writeFileSync(`${d}/rules.json`, JSON.stringify(RULES));
  const cwd = new Map<number, string>();
  const poll = setInterval(() => cwdOfClaudes().forEach((v, k) => cwd.set(k, v)), 1000);
  cwdOfClaudes().forEach((v, k) => cwd.set(k, v));
  const proc = Bun.spawn([N, "sample", "--rules", `${d}/rules.json`, "--hz", "4", "--duration-s", String(seconds), "--csv", `${d}/samples.csv`], { stdout: "pipe" });
  const raw = await new Response(proc.stdout).text();
  clearInterval(poll);
  cwdOfClaudes().forEach((v, k) => cwd.set(k, v));
  writeFileSync(`${d}/native.json`, raw);
  writeFileSync(`${d}/claude-cwd.json`, JSON.stringify([...cwd]));
  return summarize(`${d}/samples.csv`, cwd, d);
}
function summarize(csv: string, cwd: Map<number, string>, d: string): Summary {
  const lines = readFileSync(csv, "utf8").trim().split("\n").slice(1);
  type R = { t: number; pid: number; ppid: number; group: string; exe: string; fp: number; max: number; cpu: number };
  const byTick = new Map<number, R[]>();
  for (const l of lines) {
    const c = l.split(",");
    const r: R = { t: +c[0]!, pid: +c[1]!, ppid: +c[2]!, group: c[3]!, exe: c[4]!, fp: +c[5]!, max: +c[6]!, cpu: +c[7]! + +c[8]! };
    (byTick.get(r.t) ?? byTick.set(r.t, []).get(r.t)!).push(r);
  }
  const inArena = (pid: number) => (cwd.get(pid) ?? "").startsWith(ARENA);
  const MB = 1048576;
  const app: number[] = [], agents: number[] = [], total: number[] = [], counts: number[] = [], main: number[] = [], server: number[] = [],
    island: number[] = [], webkit: number[] = [], peak: number[] = [], perAgent: number[] = [];
  const firstCpu = new Map<number, number>(), lastCpu = new Map<number, number>();
  const ticks = [...byTick.keys()].sort((a, b) => a - b);
  const kept = new Map<number, string>();
  for (const t of ticks) {
    const rows = byTick.get(t)!;
    const byPid = new Map(rows.map((r) => [r.pid, r]));
    const rootOf = (r: R): R => { let cur = r; while (byPid.get(cur.ppid)?.group === "agents") cur = byPid.get(cur.ppid)!; return cur; };
    let a = 0, g = 0, n = 0, mx = 0;
    for (const r of rows) {
      if (r.group === "app") {
        a += r.fp; mx += r.max;
        if (/MacOS\/dray$/.test(r.exe) || r.exe.endsWith("/dray")) {
          // two binaries share a path: the server is the one launchd started
          if (r.pid === serverPidCache) server.push(r.fp / MB);
        }
        if (!firstCpu.has(r.pid)) firstCpu.set(r.pid, r.cpu);
        lastCpu.set(r.pid, r.cpu);
        kept.set(r.pid, r.exe);
      } else {
        const root = rootOf(r);
        if (!inArena(root.pid)) continue;
        g += r.fp;
        if (root === r) n++;
        kept.set(r.pid, `[agent] ${r.exe}`);
      }
    }
    app.push(a / MB); agents.push(g / MB); total.push((a + g) / MB); counts.push(n); peak.push(mx / MB);
    if (n > 0) perAgent.push(g / MB / n);
    const sumWhere = (f: (r: R) => boolean) => rows.filter((r) => r.group === "app" && f(r)).reduce((s, r) => s + r.fp, 0) / MB;
    main.push(sumWhere((r) => r.pid === appPidCache));
    island.push(sumWhere((r) => r.exe.includes("Dray Island")));
    webkit.push(sumWhere((r) => r.exe.includes("com.apple.WebKit")));
  }
  const wall = (ticks.at(-1)! - ticks[0]!) / 1e9;
  let cpuNs = 0;
  for (const [pid, f] of firstCpu) cpuNs += lastCpu.get(pid)! - f;
  const s: Summary = {
    ticks: ticks.length,
    app_median_mb: median(app), app_p95_mb: pct(app, 0.95), agents_median_mb: median(agents), agents_p95_mb: pct(agents, 0.95),
    total_median_mb: median(total), total_p95_mb: pct(total, 0.95), app_cpu_pct: (cpuNs / 1e9 / wall) * 100,
    agent_count_median: median(counts), main_median_mb: median(main), server_median_mb: server.length ? median(server) : NaN,
    island_median_mb: median(island), webkit_median_mb: median(webkit), app_peak_mb: Math.max(...peak),
    per_agent_p95_mb: perAgent.length ? pct(perAgent, 0.95) : 0,
  };
  writeFileSync(`${d}/summary.json`, JSON.stringify({ ...s, processes: [...kept] }, null, 1));
  return s;
}
let appPidCache = 0, serverPidCache = 0;
const refreshPids = () => { appPidCache = appPid(); serverPidCache = serverPid(); };

/** A5 + A6: just launched, settle until the app's RAM moves under 1 MB/min, then 60 s at 4 Hz with the window in front. */
async function rest() {
  quitDray();
  sleep(3000);
  run(["open", "-b", "com.yogesh.dray"]);
  sleep(5000);
  front();
  refreshPids();
  let prev = (await sample("A5-settle-0", 30)).app_median_mb;
  for (let i = 1; i <= 20; i++) {
    const cur = (await sample(`A5-settle-${i}`, 30)).app_median_mb;
    const slopePerMin = Math.abs(cur - prev) * 2;
    console.log(`settle ${i}: ${cur.toFixed(1)} MB, ${slopePerMin.toFixed(2)} MB/min`);
    if (slopePerMin < 1) break;
    prev = cur;
  }
  front();
  const s = await sample("A5", 60);
  row("A5", "total", 1, s.total_median_mb, { unit: "MB", ...s });
  row("A5", "app", 1, s.app_median_mb, { unit: "MB" });
  row("A6", "front", 1, s.app_cpu_pct, { unit: "%" });
}

// ---------- Idle repaint (#1866): the same sampler on the window as it is, labelled by LABEL ----------
const LABEL = process.env.LABEL ?? "";
/** Frames the window capture delivers in 4 s with nothing happening: a still window delivers almost none. */
function fps(name: string) {
  const d = dir("idle", name);
  const r = native(["watch", "--pid", String(front()), "--text", "QQQZZZNOPE", "--region", "0,0,100,100", "--triggers", "[]",
    "--timeout-s", "4", "--frames", `${d}/frames-${Date.now()}.json`]);
  return (r.timed_out ? JSON.parse(readFileSync(readdirLatest(d), "utf8")).frames.length : NaN) / 4;
}
function readdirLatest(d: string) {
  const files = run(["ls", "-t", d]).out.split("\n").filter((f) => f.startsWith("frames-"));
  return `${d}/${files[0]}`;
}
/** As found, window in front: settle like A5, then 60 s at 4 Hz, and the capture's frame rate. */
async function idle(name: string) {
  refreshPids();
  front();
  let prev = (await sample(`${name}-settle-0`, 30)).app_median_mb;
  for (let i = 1; i <= 6; i++) {
    const cur = (await sample(`${name}-settle-${i}`, 30)).app_median_mb;
    if (Math.abs(cur - prev) * 2 < 1) break;
    prev = cur;
  }
  front();
  const s = await sample(name, 60);
  row("idle", name, 1, s.app_cpu_pct, { unit: "%", label: LABEL, fps: fps(name), app_mb: s.app_median_mb, webkit_mb: s.webkit_median_mb, main_mb: s.main_median_mb });
}
/** WebKit's footprint every 30 s for `n` windows, window in front and nothing happening. */
async function trend(name: string, n: number) {
  refreshPids();
  const series: number[] = [];
  for (let i = 0; i < n; i++) {
    front();
    series.push(Math.round((await sample(`${name}-${i}`, 30)).webkit_median_mb));
  }
  row("trend", name, 1, series.at(-1)! - series[0]!, { unit: "MB", label: LABEL, webkit_mb: series });
}
/** A session working in another thread (a 3-minute replay stream), an idle seeded thread in front. */
async function working(name: string) {
  combo("cmd+n");
  sleep(1500);
  type("replay:stream-1");
  sleep(500);
  enter();
  sleep(4000);
  combo("cmd+shift+down"); // the next thread down the sidebar: an idle one
  sleep(3000);
  refreshPids();
  front();
  const shot = native(["screenshot", "--pid", String(front()), "--out", `${dir("idle", name)}/front.png`]);
  const s = await sample(name, 60);
  row("idle", name, 1, s.app_cpu_pct, { unit: "%", label: LABEL, fps: fps(name), app_mb: s.app_median_mb, webkit_mb: s.webkit_median_mb, shot: shot.path });
}

/** A7 (+A8 when `lag`): five new threads each streaming a 3-minute replay answer, 2 s apart. */
async function load(withLag: boolean) {
  refreshPids();
  const starts: number[] = [];
  let sampling: Promise<Summary> | null = null;
  for (let k = 1; k <= 5; k++) {
    combo("cmd+n");
    sleep(1500);
    type(`replay:stream-${k}`);
    sleep(500);
    enter();
    starts.push(Date.now());
    if (k === 1 && !withLag) sampling = sample("A7", 180);
    if (k < 5) sleep(2000);
  }
  if (!withLag) {
    const s = await sampling!;
    row("A7", "total-p95", 1, s.total_p95_mb, { unit: "MB", ...s, stream_starts_ms: starts.map((t) => t - starts[0]!) });
    return;
  }
  sleep(3000);
  const d = dir("A8", 1);
  const r = native(["lag", "--pid", String(front()), "--region", CAL.threadComposer, "--count", "60", "--interval-ms", "250", "--frames", `${d}/frames.json`]);
  writeFileSync(`${d}/lag.json`, JSON.stringify(r));
  combo("cmd+a");
  native(["keys", "--pid", String(front()), "--combo", "delete"]);
  const ms: number[] = r.samples_ms ?? [];
  row("A8", "p95", 1, r.p95 ?? null, { unit: "ms", p50: r.p50, max: ms.length ? Math.max(...ms) : null, missed: r.lost, n: ms.length });
}

/** A10: 60 s at rest, fifteen more seeded threads through the UI, then 60 s at rest again. ADEMark subtracts A5's
 *  median; the run before it here measures the same state right before the threads, so test order cannot leak in. */
async function scale(_: number) {
  refreshPids();
  front();
  const pre = await sample("A10-before", 60);
  row("A10", "rest-before", 1, pre.app_median_mb, { unit: "MB", ...pre });
  const a5AppMb = pre.app_median_mb;
  for (let i = 1; i <= 15; i++) {
    const before = (await stats()).by_session.seed ?? 0;
    combo("cmd+n");
    sleep(1500);
    type("replay:seed");
    sleep(300);
    enter();
    await waitReplay("seed", before);
    sleep(2000);
  }
  sleep(10_000);
  refreshPids();
  front();
  const s = await sample("A10", 60);
  row("A10", "rest-20", 1, s.app_median_mb, { unit: "MB", ...s });
  row("A10", "mb-per-thread", 1, (s.app_median_mb - a5AppMb) / 15, { unit: "MB", a5_app_mb: a5AppMb });
}

/** A11: build the long thread through the app, then switch to it from a short thread, 5 times. */
async function long(reps: number, build: boolean) {
  const markers = '["THREAD-END","NGTHREAEND","NGTHREAFEND"]';
  if (build) {
    combo("cmd+n");
    sleep(1500);
    type("replay:long-2000");
    sleep(300);
    enter();
    const d = dir("A11", "build");
    const built = native(["watch", "--pid", String(front()), "--texts", markers, "--region", CAL.threadRect, "--triggers", "[]",
      "--timeout-s", "900", "--frames", `${d}/frames.json`], 1_000_000);
    console.log("built", JSON.stringify(built));
    // the short thread opened after it, so it sits above the long one in the sidebar's order
    const before = (await stats()).by_session.seed ?? 0;
    combo("cmd+n");
    sleep(1500);
    type("replay:seed");
    sleep(300);
    enter();
    await waitReplay("seed", before);
    sleep(3000);
  }
  for (let rep = 1; rep <= reps; rep++) {
    const d = dir("A11", rep);
    writeFileSync(`${d}/short.json`, JSON.stringify([{ kind: "keys", combo: "cmd+shift+up" }]));
    writeFileSync(`${d}/long.json`, JSON.stringify([{ kind: "keys", combo: "cmd+shift+down" }]));
    const setup = native(["watch", "--pid", String(front()), "--texts", '["unchanged"]', "--nearly", "--region", CAL.threadRect,
      "--triggers", rep === 1 ? "[]" : `${d}/short.json`, "--timeout-s", "10", "--frames", `${d}/frames-setup.json`]);
    const opened = native(["watch", "--pid", String(front()), "--texts", markers, "--region", CAL.threadRect,
      "--triggers", `${d}/long.json`, "--timeout-s", "30", "--frames", `${d}/frames-open.json`]);
    const bad = setup.timed_out || setup.error ? "the short thread did not show before the open" : opened.error ?? (opened.timed_out ? "timed_out" : null);
    row("A11", "open", rep, bad ? null : opened.ms, { unit: "ms", invalid: bad, seen_text: opened.seen_text });
    const sc = native(["scroll", "--pid", String(front()), "--region", CAL.threadRect, "--count", "20", "--hz", "60", "--lines", "5", "--frames", `${d}/frames-scroll.json`]);
    row("A11", "scroll-gaps", rep, sc.gaps_over_33ms ?? null, { unit: "frames", max_gap_ms: sc.max_gap_ms });
    native(["scroll", "--pid", String(front()), "--region", CAL.threadRect, "--count", "40", "--hz", "60", "--lines", "-5", "--frames", `${d}/frames-return.json`]);
    sleep(1000);
    if (rep === reps) break;
  }
}

// ---------- B1 / B3: tokens ----------
const CAPTURE = "/tmp/ademark-run/capture.jsonl";
const B3_PROMPT = "Read src/paginate.ts and src/dates.ts. Explain what each function does and list every bug you find with the line number. Do not change any file.";
function captureSince(mark: number) {
  const lines = existsSync(CAPTURE) ? readFileSync(CAPTURE, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [];
  const mine = lines.filter((j: any) => j.t >= mark);
  return { starts: mine.filter((j: any) => j.start), ends: mine.filter((j: any) => !j.start) };
}
/** New thread, the prompt, Enter; then wait for every request to end and 30 s of quiet (TESTS.md B1 step 2). */
async function tokens(test: "B1" | "B3", prompt: string, reps: number) {
  for (let rep = START; rep < START + reps; rep++) {
    combo("cmd+n");
    sleep(1500);
    const mark = Date.now();
    type(prompt);
    sleep(500);
    enter();
    const cap = Date.now() + 15 * 60_000;
    let quietSince = Date.now(), seen = 0;
    while (Date.now() < cap) {
      const { starts, ends } = captureSince(mark);
      if (starts.length + ends.length !== seen) { seen = starts.length + ends.length; quietSince = Date.now(); }
      const opusDone = ends.some((e: any) => e.model.includes("opus") && e.path.endsWith("/v1/messages"));
      if (opusDone && starts.length === ends.length && Date.now() - quietSince >= 30_000) break;
      sleep(1000);
    }
    const { starts, ends } = captureSince(mark);
    const msgs = ends.filter((e: any) => e.path.endsWith("/v1/messages") && e.usage);
    const sum = (f: (e: any) => boolean) => msgs.filter(f).reduce((a: any, e: any) => {
      for (const k of ["input", "cache_write", "cache_read", "output"]) a[k] += e.usage[k];
      return a;
    }, { input: 0, cache_write: 0, cache_read: 0, output: 0 });
    const all = sum(() => true), haiku = sum((e) => e.model.includes("haiku")), opus = sum((e) => e.model.includes("opus"));
    const total = all.input + all.cache_write + all.cache_read + all.output;
    row(test, "total", rep, total, { unit: "tokens", parts: all, opus, haiku, requests: msgs.length,
      by_model: msgs.map((e: any) => `${e.model}:${e.usage.input + e.usage.cache_write + e.usage.cache_read + e.usage.output}`),
      unfinished: starts.length - ends.length });
  }
}

const [test, arg] = process.argv.slice(2);
const reps = Number(arg ?? 6);
const START = Number(process.argv[4] ?? 1);
switch (test) {
  case "relaunch": await launch("A2", reps); break;
  case "cold": await launch("A1", reps); break;
  case "newthread": await newThread(reps); break;
  case "firstword": await firstWord(reps); break;
  case "rest": await rest(); break;
  case "load": await load(false); break;
  case "lag": await load(true); break;
  case "scale": await scale(Number(arg)); break;
  case "long": await long(5, arg !== "nobuild"); break;
  case "hello": await tokens("B1", "hi", reps); break;
  case "real": await tokens("B3", B3_PROMPT, reps); break;
  case "idle": await idle(arg ?? "idle"); break;
  case "trend": await trend(arg ?? "trend", Number(process.argv[4] ?? 10)); break;
  case "working": await working(arg ?? "working"); break;
  case "fps": console.log(fps(arg ?? "fps")); break;
  case "sample": refreshPids(); console.log(JSON.stringify(await sample(`adhoc-${Date.now()}`, Number(arg ?? 10)))); break;
  default: console.error("unknown test"); process.exit(2);
}
