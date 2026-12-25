#!/usr/bin/env node
// What an app costs on a Mac, where run.mjs cannot drive it: CPU and memory of
// every process it has, its web page's and its browser's too. Load it with
// bench/load.mjs first; bench/README.md has the whole order.
//
//   node bench/mac.mjs watch [--minutes 15]         who is in front, every 30 s
//   node bench/mac.mjs round <app binary>           open, front, covered, minimised, close
//   node bench/mac.mjs idle <app binary>            open, a quiet task, close
//   node bench/mac.mjs feel <app binary>            launch, a long chat and typing, timed off the screen
//   node bench/mac.mjs scroll <app binary>          250 wheel notches up and down a long chat, and a long diff
//   node bench/mac.mjs open <app binary>            starts it on the bench home
//   node bench/mac.mjs cost <label> [--secs 12]     what it spends now
//   node bench/mac.mjs soak [--minutes 15]          memory a minute, then CPU
//   node bench/mac.mjs close
//
// `--browser` on round and idle opens page.html in front, counts it and closes it
// after; on cost and soak a page is open already. Without it a browser in the app
// is an error, so it can never slip into the numbers.

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

import { benchEnv, checkBrowser, processes, serverPid, tree } from "./procs.mjs";

const argv = process.argv.slice(2);
const option = (name, or) => {
  const at = argv.indexOf(name);
  return at < 0 ? or : argv.splice(at, 2)[1];
};
const flag = (name) => argv.includes(name) && argv.splice(argv.indexOf(name), 1).length > 0;
const root = path.resolve(option("--home", path.join(os.homedir(), ".dray-bench")));
const secs = Number(option("--secs", 12));
const minutes = Number(option("--minutes", 15));
const browser = flag("--browser");
const [verb, arg] = argv;
const stateFile = path.join(root, "mac-app.json");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The page's own processes, which launchd starts and no tree holds. */
const webkit = () => processes().filter((p) => p.args.includes("com.apple.WebKit.")).map((p) => p.pid);

/** This Mac's real Dray keeps a launchd job of this name, and a build that knows it would replace it. */
const REAL_JOB = "com.yogesh.dray.server";

async function open() {
  if (!arg) throw new Error("name the app's binary");
  const binary = fs.realpathSync(arg);
  if (binary.includes(".app/")) throw new Error("not an installed app: it would take over this Mac's own Dray server");
  if (fs.readFileSync(binary).includes(REAL_JOB)) {
    throw new Error(`this build names ${REAL_JOB}, and would stop this Mac's own Dray server: build it as bench/README.md says`);
  }
  if (!serverPid(root)) throw new Error("start the load first: bench/load.mjs start");
  const before = new Set(webkit());
  const log = fs.openSync(path.join(root, `${path.basename(binary)}.log`), "a");
  const child = spawn(binary, [], { env: benchEnv(root), detached: true, stdio: ["ignore", log, log] });
  child.unref();
  await sleep(6000);
  try {
    // The same frame for both, wherever each chose to open.
    const frame = [120, 40, 1200, 800];
    helper("frame", child.pid, ...frame);
    await sleep(500);
    const w = JSON.parse(helper("window", child.pid));
    if (!w.shown || [w.x, w.y, w.width, w.height].some((n, i) => n !== frame[i])) throw new Error(`its window is ${JSON.stringify(w)}, not ${frame}`);
  } catch (e) {
    child.kill();
    throw e;
  }
  const page = webkit().filter((pid) => !before.has(pid));
  fs.writeFileSync(stateFile, JSON.stringify({ pid: child.pid, page, name: path.basename(binary) }));
  console.log(JSON.stringify({ app: child.pid, page }));
}

const held = () => JSON.parse(fs.readFileSync(stateFile, "utf8"));

function pids(app) {
  const own = checkBrowser(app.pid, root, browser);
  const alive = new Set(processes().map((p) => p.pid));
  if (!alive.has(app.pid)) throw new Error("the app is not running");
  if (app.page.some((p) => !alive.has(p))) throw new Error("a process of its page has gone, and a new one is not counted: open the app again");
  return [...new Set([...tree(app.pid).map((p) => p.pid), ...app.page, ...own])].filter((p) => alive.has(p));
}

/** CPU seconds since each process began, by pid: `[[dd-]hh:]mm:ss.cc`. */
function clocks() {
  const out = execFileSync("ps", ["-axo", "pid=,time="], { encoding: "utf8", maxBuffer: 1 << 24 });
  return new Map(out.trim().split("\n").map((line) => {
    const [pid, t] = line.trim().split(/\s+/);
    return [Number(pid), t.split(/[-:]/).reduce((s, n, i, all) => s * (i === 1 && all.length === 4 ? 24 : 60) + Number(n), 0)];
  }));
}

/** Megabytes as Activity Monitor counts them, shared pages left out. */
function memory(of) {
  const unit = { B: 1 / 1048576, KB: 1 / 1024, MB: 1, GB: 1024 };
  return Math.round(of.reduce((sum, pid) => {
    const m = /phys_footprint:\s+([\d.]+)\s*([KMG]?B)/.exec(execFileSync("footprint", [String(pid)], { encoding: "utf8" }));
    if (!m) throw new Error(`footprint said nothing of ${pid}`);
    return sum + Number(m[1]) * unit[m[2]];
  }, 0));
}

const helper = (...args) => execFileSync(path.join(root, "macwin"), args.map(String), { encoding: "utf8" });
const front = () => JSON.parse(helper("front"));
const BUILDS = /(^|\/)(cargo|rustc|xcodebuild|swift-frontend|clang|ld)(\s|$)/;

/**
 * CPU over `secs`, as % of one core, with the app's millions of instructions a
 * second and milliwatts, which a slower core does not swell. WindowServer's, and that of
 * everything but the app and the load, which says whether the Mac was quiet.
 * `touched` is a key or the pointer used by hand meanwhile: drop that reading.
 */
async function cost(app) {
  const of = pids(app);
  const load = tree(serverPid(root), processes().map((p) => ({ ...p, args: p.args.replace("--serve", "") }))).map((p) => p.pid);
  const screen = processes().filter((p) => p.args.includes("/WindowServer")).map((p) => p.pid);
  const work = () => JSON.parse(helper("spent", ...of));
  const [t, a, from] = [performance.now(), clocks(), work()];
  await sleep(secs * 1000);
  const [to, b, took] = [work(), clocks(), (performance.now() - t) / 1000];
  const spent = (pids) => +(pids.reduce((sum, p) => sum + (b.get(p) ?? 0) - (a.get(p) ?? 0), 0) / took * 100).toFixed(1);
  const ours = new Set([...of, ...load, ...screen]);
  // One opened or shut midway was counted for part of the time only.
  checkBrowser(app.pid, root, browser);
  const { name, idle } = front();
  return {
    app: app.name, cpu: spent(of), minstr: Math.round((to.instructions - from.instructions) / took / 1e6), mw: Math.round((to.energy - from.energy) / took / 1e6), mb: memory(of), processes: of.length, browser, windowServer: spent(screen), load: spent(load),
    others: spent([...b.keys()].filter((p) => a.has(p) && !ours.has(p))), builds: processes().filter((p) => BUILDS.test(p.args)).length,
    front: name, touched: idle < took + 1, at: new Date().toISOString(),
  };
}

/** Brings the app forward and says so only once it is. */
async function forward(pid) {
  for (let n = 0; n < 20; n++) {
    helper("activate", pid);
    await sleep(250);
    if (front().pid === pid) return;
  }
  throw new Error("could not bring the app to the front");
}

async function place(name) {
  const { pid } = held();
  await forward(pid);
  helper("click", pid, ...P[name]);
}

/** Read again, up to three times, where a build got in the way. */
async function clean(label, ready) {
  for (let n = 0; n < 3; n++) {
    await ready();
    const got = { label, ...(await cost(held())) };
    got.dropped = got.touched || got.builds > 0;
    console.log(JSON.stringify(got));
    fs.appendFileSync(path.join(root, "mac.jsonl"), JSON.stringify(got) + "\n");
    if (!got.dropped) return;
    // Not again: the next try would take the front from whoever is there.
    if (got.touched) throw new Error("somebody is using the Mac");
  }
}

async function round() {
  await open();
  const { pid } = held();
  let cover;
  try {
    await place("bot");
    if (browser) await openPage(pid);
    await sleep(10_000);
    await clean("front", () => forward(pid));
    await clean("covered", async () => {
      cover?.kill();
      cover = spawn(path.join(root, "macwin"), ["cover", String(secs + 20)], { stdio: "ignore" });
      await sleep(5000);
      if (front().pid !== cover.pid) throw new Error("the cover is not in front");
    });
    cover.kill();
    await forward(pid);
    await clean("minimised", async () => {
      helper("minimise", pid);
      await sleep(5000);
      if (JSON.parse(helper("window", pid)).shown) throw new Error("the window is still on screen");
    });
    helper("restore", pid);
    if (browser) await closePage(pid);
  } finally {
    cover?.kill();
    await verbs.close();
  }
}

/** A quiet task in front, with no load behind it. */
async function idle() {
  await open();
  try {
    await place("open1");
    if (browser) await openPage(held().pid);
    await sleep(10_000);
    await clean("idle", () => forward(held().pid));
    if (browser) await closePage(held().pid);
  } finally {
    await verbs.close();
  }
}

const PORT = 4199;
/** `page.html` in a tab of its own, in front. */
async function openPage(pid) {
  const html = fs.readFileSync(new URL("./page.html", import.meta.url));
  const web = http.createServer((_, res) => res.setHeader("content-type", "text/html").end(html)).listen(PORT, "127.0.0.1");
  await sleep(1500);
  await forward(pid);
  await steps([`key ${pid} 17 cmd`, "sleep 2500", `type ${pid} 40 localhost:${PORT}`, `key ${pid} 36`]);
  await sleep(8000);
  helper("shot", pid, path.join(root, `${held().name}-page.png`));
  web.close();
}

/** A tab outlives the app, and the next run opens its own. */
async function closePage(pid) {
  await forward(pid);
  await steps([`key ${pid} 13 cmd`, "sleep 1500"]);
}

/** Steps with nothing watched, and this process free to answer meanwhile. */
const steps = (list) => new Promise((done, failed) => {
  const child = spawn(path.join(root, "macwin"), ["drive", "0", "0", "20", "20"], { stdio: ["pipe", "ignore", "inherit"] });
  child.on("exit", (code) => (code ? failed(new Error("a step was refused")) : done()));
  child.stdin.end(list.join("\n") + "\n");
});

const P = JSON.parse(fs.readFileSync(new URL("./places.json", import.meta.url), "utf8"));
let acted = Date.now();
/** Takes the steps while watching a part of the window, and answers what the screen showed when. */
function drive([x, y], [px, py, w, h], steps) {
  // Not since our own last click or key, so by hand.
  if (front().idle + 2 < (Date.now() - acted) / 1000 && acted > began) throw new Error("somebody is using the Mac");
  const said = execFileSync(path.join(root, "macwin"), ["drive", x + px, y + py, w, h].map(String), { input: steps.join("\n") + "\n", encoding: "utf8", env: benchEnv(root), maxBuffer: 1 << 26 });
  acted = Date.now();
  const log = said.split("\n").filter(Boolean).map((l) => l.split(" ")).map(([t, what, arg]) => ({ t: Number(t), what, arg }))
    // A frame is heard of after it is shown, so a key may be printed before it.
    .sort((a, b) => a.t - b.t);
  const [ours, end] = [log.findLast((e) => e.what === "in"), log.findLast((e) => e.what === "idle")];
  if (ours && Number(end.arg) + 200 < end.t - ours.t) throw Object.assign(new Error("somebody used the Mac meanwhile: take it again"), { stdout: said });
  return log;
}
const began = Date.now();

/** From the last input to the first changed frame, and to the one after which the part stayed as it ended. */
function settled(log) {
  const from = log.findLast((e) => e.what === "in").t;
  const before = log.findLast((e) => e.what === "frame" && e.t < from)?.arg;
  const frames = log.filter((e) => e.what === "frame" && e.t >= from && e.arg !== before);
  let done;
  for (const f of frames.toReversed()) {
    if (f.arg !== frames.at(-1).arg) break;
    done = f.t;
  }
  return { first: Math.round(frames[0]?.t - from), done: Math.round(done - from), frames: frames.length };
}

const TEXT = "the order page reads each row from a list the server keeps and the total moves";

/** Between two keys, in ms: longer than any takes to show, or a frame could be either's. */
const APART = 150;

/** One launch, one long chat it has not opened, and one line typed while a reply streams. */
async function feel() {
  const binary = fs.realpathSync(arg);
  if (binary.includes(".app/") || fs.readFileSync(binary).includes(REAL_JOB)) throw new Error("not this build: see open()");
  if (!serverPid(root)) throw new Error("start the load first: bench/load.mjs start");
  const name = path.basename(binary);
  const frame = [120, 40, 1200, 800];
  const logFile = path.join(root, `${name}.log`);
  fs.closeSync(fs.openSync(logFile, "a"));
  const corners = path.join(root, "corners.json");
  const known = fs.existsSync(corners) ? JSON.parse(fs.readFileSync(corners, "utf8")) : {};
  const at = known[name] ?? frame;
  let start;
  try {
    start = drive(at, P.sidebar, ["sleep 300", `launch ${binary} ${logFile}`, "sleep 6000"]);
  } catch (e) {
    // It may be up already, and nothing else knows of it yet.
    const up = Number(/ pid (\d+)/.exec(e.stdout ?? "")?.[1]);
    if (up) process.kill(up, "SIGTERM");
    throw e;
  }
  const pid = Number(start.find((e) => e.what === "pid").arg);
  fs.writeFileSync(stateFile, JSON.stringify({ pid, page: [], name }));
  try {
    await felt(pid, name, start, { at, known, corners, frame });
  } finally {
    await verbs.close();
  }
}

async function felt(pid, name, start, { at, known, corners, frame }) {
  const own = JSON.parse(helper("window", pid));
  const row = { app: name, start: settled(start) };
  // Where it opens by itself, for the next launch to watch.
  fs.writeFileSync(corners, JSON.stringify({ ...known, [name]: [own.x, own.y] }));
  if (own.x !== at[0] || own.y !== at[1]) row.start = `watched the wrong place: it opens at ${own.x},${own.y}`;
  helper("frame", pid, ...frame);
  const go = async (to, wait) => { await place(to); acted = Date.now(); await sleep(wait); };
  await go("open1", 2500);
  row.chat = settled(drive(frame, P.chat, ["sleep 300", `click ${pid} ${P.long.join(" ")}`, "sleep 3500"]));
  await go("stream", 2500);
  await go("composer", 500);
  execFileSync("node", [new URL("./load.mjs", import.meta.url).pathname, "--home", root, "send", "stream", "stream 30 18"]);
  await sleep(2500);
  const typed = drive(frame, P.composer_text, ["sleep 300", `type ${pid} ${APART} ${TEXT}`, "sleep 500"]);
  const [waits, waiting] = [[], []];
  let shown;
  for (const e of typed) {
    if (e.what === "in") waiting.push(e.t);
    else if (e.what === "frame" && e.arg !== shown) {
      while (waiting.length) waits.push(e.t - waiting.shift());
      shown = e.arg;
    }
  }
  waits.sort((a, b) => a - b);
  const q = (n) => +waits[Math.min(waits.length - 1, Math.floor(n * waits.length))].toFixed(1);
  row.key = { median: q(0.5), p95: q(0.95), worst: q(1), n: waits.length };
  helper("shot", pid, path.join(root, `${name}-typed.png`));
  drive(frame, [0, 0, 20, 20], [`clear ${pid}`, "sleep 200"]);
  // The reply ends while it is on screen: left unread, its row moves the others.
  await sleep(8000);
  console.log(JSON.stringify(row));
  fs.appendFileSync(path.join(root, "feel.jsonl"), JSON.stringify(row) + "\n");
}

/** Frames of the watched part while the wheel turns, and what the app spent on them. */
async function scroll() {
  await open();
  try {
    const { pid } = held();
    const row = { app: held().name };
    const pass = async (label, part, at, px) => {
      await forward(pid);
      const of = pids(held());
      const [t, a] = [performance.now(), clocks()];
      const log = drive([120, 40], part, ["sleep 300", `wheel ${pid} 250 ${px} 16 ${at.join(" ")}`, "sleep 600"]);
      const [b, took] = [clocks(), (performance.now() - t) / 1000];
      const ins = log.filter((e) => e.what === "in");
      const [from, to] = [ins[0].t, ins.at(-1).t];
      const frames = log.filter((e, i) => e.what === "frame" && e.t >= from && e.t <= to + 50);
      const seen = frames.filter((e, i) => e.arg !== frames[i - 1]?.arg);
      const gaps = seen.slice(1).map((e, i) => e.t - seen[i].t).sort((x, y) => x - y);
      const q = (n) => +gaps[Math.min(gaps.length - 1, Math.floor(n * gaps.length))].toFixed(1);
      // One long wait and three short ones are not the same to look at, so both.
      const missed = gaps.reduce((sum, g) => sum + Math.max(0, Math.round(g / q(0.05)) - 1), 0);
      row[label] = {
        median: q(0.5), p95: q(0.95), worst: q(1), over25: gaps.filter((g) => g > 25).length, missed, frames: seen.length, first: Math.round(seen[0].t - from), over: Math.round(to - from),
        cpu: +(of.reduce((sum, p) => sum + (b.get(p) ?? 0) - (a.get(p) ?? 0), 0) / took * 100).toFixed(1),
      };
    };
    await place("long");
    acted = Date.now();
    await sleep(4000);
    await pass("chatUp", P.chat, P.middle, 120);
    await pass("chatDown", P.chat, P.middle, -120);
    await place("diff");
    await sleep(2500);
    await steps([`key ${pid} 14 cmd`, "sleep 2500", ...P.diff_files.flatMap((at) => [`click ${pid} ${at.join(" ")}`, "sleep 800"])]);
    acted = Date.now();
    helper("shot", pid, path.join(root, `${held().name}-diff.png`));
    const diff = [P.diff_middle[0] - 200, 200, 400, 500];
    await pass("diffDown", diff, P.diff_middle, -120);
    await pass("diffUp", diff, P.diff_middle, 120);
    console.log(JSON.stringify(row));
    fs.appendFileSync(path.join(root, "scroll.jsonl"), JSON.stringify(row) + "\n");
  } finally {
    await verbs.close();
  }
}

const verbs = {
  open,
  scroll,
  round,
  idle,
  feel,
  place: () => place(arg),
  async watch() {
    for (const end = Date.now() + minutes * 60_000; Date.now() < end; await sleep(30_000)) {
      fs.appendFileSync(path.join(root, "front.log"), JSON.stringify({ at: new Date().toISOString(), ...front(), load: os.loadavg()[0] }) + "\n");
    }
  },
  async cost() {
    console.log(JSON.stringify({ label: arg ?? "", ...(await cost(held())) }));
  },
  async soak() {
    const mb = [];
    for (let n = 0; n <= minutes; n++) {
      if (front().idle + 2 < (Date.now() - began) / 1000) throw new Error("somebody is using the Mac");
      mb.push(memory(pids(held())));
      if (n < minutes) await sleep(60_000);
    }
    console.log(JSON.stringify({ label: "soak", minutes: mb }));
    await clean("soak", () => forward(held().pid));
  },
  async close() {
    const { pid } = held();
    // Only the one this script started: a pid is handed out again.
    if (tree(pid).some((p) => p.pid === pid && p.args.includes(held().name))) process.kill(pid, "SIGTERM");
    fs.rmSync(stateFile);
  },
};
if (!verbs[verb]) throw new Error(`one of: ${Object.keys(verbs).join(", ")}`);
await verbs[verb]();
process.exit(0);
