#!/usr/bin/env node
// Measures one desktop app under bench/load.mjs, from outside: what it costs,
// how soon it is usable, and how its frames come while somebody uses it. The
// React app and this one are driven by the same clicks at the same places.
//
//   node bench/run.mjs <app binary> <scene>… [--home DIR] [--runs 3] [--json FILE] [--browser]
//
// Scenes: load (front, covered, minimised), idle, start, cold, chat, switch,
// type, scroll, diff, soak. `--browser` opens page.html beside load, idle and
// soak and counts its Chromium. See bench/README.md for what each needs and means.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { benchEnv, checkBrowser, serverPid, tree as treeOf } from "./procs.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const option = (name, or) => {
  const at = argv.indexOf(name);
  return at < 0 ? or : argv.splice(at, 2)[1];
};
const root = path.resolve(option("--home", path.join(os.homedir(), ".dray-bench")));
const runs = Number(option("--runs", 3));
const out = option("--json");
const secs = Number(option("--secs", 12));
const minutes = Number(option("--minutes", 15));
const browser = argv.includes("--browser") && !!argv.splice(argv.indexOf("--browser"), 1);
const [binary, ...wanted] = argv;
const XBENCH = process.env.XBENCH ?? path.join(root, "xbench");
/** The window, and the size of its frame's inside: the same for both apps. */
const SIZE = [1200, 800];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sh = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
const load = (...args) => sh("node", path.join(HERE, "load.mjs"), ...args, "--home", root);

const HZ = Number(sh("getconf", "CLK_TCK"));
const read = (file) => { try { return fs.readFileSync(file, "utf8"); } catch { return ""; } };
const stat = (file) => read(file).replace(/^.*\) /s, "").split(" ");

const tree = (pid) => treeOf(pid).map((p) => p.pid);
const ticks = (file) => { const s = stat(file); return Number(s[11]) + Number(s[12]) || 0; };
const pss = (pids) => pids.reduce((sum, p) => sum + Number(/^Pss:\s+(\d+)/m.exec(read(`/proc/${p}/smaps_rollup`))?.[1] ?? 0), 0) / 1024;

/** What this run put on the machine, taken off again however it ends. */
let opened, sheet, page;
process.on("exit", () => {
  sheet?.kill();
  page?.kill();
  for (const p of opened ? tree(opened.pid) : []) try { process.kill(p, "SIGKILL"); } catch {}
});
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => process.exit(1));

/** Every process of the app's, a browser's that left its tree too. */
const pidsOf = (app) => [...new Set([...tree(app.pid), ...checkBrowser(app.pid, root, browser)])];

/** CPU over `seconds` as % of one core, in all and on the thread that draws, and PSS in MB. */
async function cost(app, seconds = secs) {
  const pids = pidsOf(app);
  const main = pids.find((p) => read(`/proc/${p}/comm`).startsWith("WebKitWebProc")) ?? app.pid;
  const all = () => pids.reduce((sum, p) => sum + ticks(`/proc/${p}/stat`), 0);
  const one = () => ticks(`/proc/${main}/task/${main}/stat`);
  const [t, a, m] = [performance.now(), all(), one()];
  await sleep(seconds * 1000);
  // One that started midway was in only part of the numbers.
  checkBrowser(app.pid, root, browser);
  const over = (n) => +((n / HZ / ((performance.now() - t) / 1000)) * 100).toFixed(1);
  return { cpu: over(all() - a), main: over(one() - m), mb: Math.round(pss(pids)) };
}

function windowOf(pids) {
  for (const id of spawnSync("xdotool", ["search", "--onlyvisible", "--name", "^Dray"], { encoding: "utf8" }).stdout.split("\n").filter(Boolean)) {
    const pid = Number(spawnSync("xdotool", ["getwindowpid", id], { encoding: "utf8" }).stdout);
    if (pids.includes(pid)) return id;
  }
}

async function open() {
  if (!serverPid(root)) throw new Error("start the load first: bench/load.mjs start");
  const env = benchEnv(root);
  delete env.WAYLAND_DISPLAY;
  const log = fs.openSync(path.join(root, `${path.basename(binary)}.log`), "a");
  const started = performance.now();
  const child = spawn(path.resolve(binary), [], { env, detached: true, stdio: ["ignore", log, log] });
  child.unref();
  opened = child;
  let win;
  for (let n = 0; n < 1500 && !win; n++) {
    win = windowOf([child.pid]);
    if (!win) await sleep(10);
  }
  if (!win) throw new Error("no window came up");
  return { pid: child.pid, win, started, child };
}

async function place(app) {
  spawnSync("wmctrl", ["-i", "-r", app.win, "-b", "remove,maximized_vert,maximized_horz"]);
  spawnSync("xdotool", ["windowsize", "--sync", app.win, ...SIZE.map(String)]);
  spawnSync("xdotool", ["windowmove", app.win, "200", "100"]);
  spawnSync("xdotool", ["windowactivate", "--sync", app.win]);
  await sleep(500);
}

async function close(app) {
  // A tab outlives the app, and the next run opens its own.
  if (browser) {
    // The keys go to whatever window has the focus, which a minimised one has given away.
    await place(app);
    if (sh("xdotool", "getactivewindow") !== app.win) throw new Error("the app would not come to the front: close its page by hand");
    drive(app, ["key ctrl+w", "sleep 1500"]);
  }
  const pids = tree(app.pid);
  try { process.kill(app.pid, "SIGTERM"); } catch {}
  for (let n = 0; n < 50 && pids.some((p) => fs.existsSync(`/proc/${p}`)); n++) await sleep(100);
  for (const p of pids) try { process.kill(p, "SIGKILL"); } catch {}
  opened = undefined;
  await sleep(500);
}

/** Runs steps in the app's window and reads the clock back. */
function drive(app, steps) {
  const said = execFileSync(XBENCH, [app.win], { input: steps.join("\n") + "\n", encoding: "utf8", maxBuffer: 1 << 28 });
  return said.split("\n").filter(Boolean).map((l) => {
    const [t, what, arg] = l.split(" ");
    return { t: Number(t), what, arg };
  });
}

const sorted = (xs) => [...xs].sort((a, b) => a - b);
const at = (xs, q) => sorted(xs)[Math.min(xs.length - 1, Math.floor(q * xs.length))];
const ms = (n) => (n === undefined ? null : +n.toFixed(1));

/** Frames in a part of the log, as gaps between one and the next. */
const gaps = (log) => {
  const t = log.filter((e) => e.what === "frame").map((e) => e.t);
  return t.slice(1).map((x, i) => x - t[i]);
};
const spread = (xs) => (xs.length ? { median: ms(at(xs, 0.5)), p95: ms(at(xs, 0.95)), worst: ms(Math.max(...xs)), n: xs.length } : null);

/** From an input to the first frame, and to the frame after which the watched part stayed as it ended. */
function settled(log) {
  const from = log.findLast((e) => e.what === "in").t;
  const before = log.findLast((e) => e.what === "frame" && e.t < from)?.arg;
  const all = log.filter((e) => e.what === "frame" && e.t >= from);
  // The row under the pointer is drawn first, with the watched part as it was.
  const frames = all.slice(Math.max(0, all.findIndex((f) => f.arg !== before)));
  const last = frames.at(-1)?.arg;
  if (last === undefined || last === before) throw new Error("the click changed nothing in the watched part");
  let when;
  for (const f of frames.toReversed()) {
    if (f.arg !== last) break;
    when = f.t;
  }
  return { first: frames[0] ? frames[0].t - from : undefined, done: when && when - from };
}

/** Where things are, in the window. The two apps are laid out alike to the pixel. */
const P = JSON.parse(fs.readFileSync(path.join(HERE, "places.json"), "utf8"));
const click = (name) => `click ${P[name].join(" ")}`;
const watch = (name) => `watch ${P[name].join(" ")}`;

async function ready(first) {
  const app = await open();
  await sleep(3000);
  await place(app);
  if (first) drive(app, [click(first), "sleep 2500"]);
  if (browser) drive(app, ["key ctrl+t", "sleep 2500", "type 30 localhost", "key shift+colon", `type 30 ${PORT}`, "key Return", "sleep 6000"]);
  return app;
}

const PORT = 4199;
// A process of its own: this one stops while xbench works, and would answer nothing.
const SERVE = `const html = fs.readFileSync(process.argv[1]); http.createServer((_, res) => res.end(html)).listen(${PORT}, "127.0.0.1")`;
if (browser) page = spawn(process.execPath, ["-e", SERVE, path.join(HERE, "page.html")], { stdio: "ignore" });

/** A plain window over the whole screen. */
async function cover() {
  sheet = spawn(XBENCH, ["cover"], { stdio: "ignore" });
  await sleep(800);
  return () => sheet.kill();
}

/** Runs the steps and says what the app spent on it. */
async function spent(app, steps) {
  const pids = tree(app.pid);
  const all = () => pids.reduce((sum, p) => sum + ticks(`/proc/${p}/stat`), 0);
  const [t, a] = [performance.now(), all()];
  const log = drive(app, steps);
  return { log, cpu: +(((all() - a) / HZ / ((performance.now() - t) / 1000)) * 100).toFixed(0) };
}

let corner;
/** Where the app puts its window by itself, which a watch on the screen has to know. */
async function cornerOf() {
  const app = await open();
  await sleep(4000);
  const at = cornerNow(app);
  await close(app);
  return at;
}

function cornerNow(app) {
  const said = sh("xwininfo", "-id", app.win);
  return ["X", "Y"].map((a) => Number(new RegExp(`Absolute upper-left ${a}:\\s+(-?\\d+)`).exec(said)[1]));
}

async function launch(cold) {
  corner ??= await cornerOf();
  if (cold) {
    sh("sync");
    execFileSync("sudo", ["-n", "sh", "-c", "echo 3 > /proc/sys/vm/drop_caches"]);
    await sleep(1500);
  }
  const rootWin = /id: (0x\w+)/.exec(sh("xwininfo", "-root"))[1];
  const watcher = spawn(XBENCH, [rootWin], { stdio: ["pipe", "pipe", "inherit"] });
  let text = "";
  watcher.stdout.on("data", (b) => (text += b));
  const [x, y, w, h] = P.sidebar;
  watcher.stdin.end(`watch ${x + corner[0]} ${y + corner[1]} ${w} ${h}\nsleep 500\nmark go\nsleep ${cold ? 12000 : 7000}\n`);
  await sleep(500);
  const began = Number(process.hrtime.bigint()) / 1e6;
  const app = await open();
  await new Promise((r) => watcher.on("close", r));
  const now = cornerNow(app);
  if (String(now) !== String(corner)) throw new Error(`watched the wrong place: it opened at ${now}, not ${corner}`);
  const log = text.split("\n").filter(Boolean).map((l) => l.split(" ")).map(([t, what, arg]) => ({ t: +t, what, arg }));
  const before = log.findLast((e) => e.what === "frame" && e.t < began)?.arg;
  const frames = log.filter((e) => e.what === "frame" && e.t >= began && e.arg !== before);
  const stays = frames.findLastIndex((f) => f.arg !== frames.at(-1).arg) + 1;
  const row = { first: Math.round(frames[0].t - began), usable: Math.round(frames[stays].t - began), mb: Math.round(pss(tree(app.pid))) };
  await close(app);
  return row;
}

const scenes = {
  /** Eighty tasks busy, the bot's chat open: in front, covered, minimised. */
  async load() {
    const app = await ready("bot");
    await sleep(5000);
    const front = await cost(app);
    const uncover = await cover();
    await sleep(1500);
    const covered = await cost(app);
    uncover();
    await sleep(500);
    sh("xdotool", "windowminimize", app.win);
    await sleep(1500);
    const minimised = await cost(app);
    await close(app);
    return { front, covered, minimised };
  },
  async idle() {
    const app = await ready("open1");
    await sleep(4000);
    const row = await cost(app);
    await close(app);
    return row;
  },
  start: () => launch(false),
  cold: () => launch(true),
  /** A chat of a few thousand events, never opened in this run. */
  async chat() {
    const app = await ready("open1");
    const { first, done } = settled(drive(app, [watch("chat"), "sleep 300", click("long"), "sleep 3500"]));
    await close(app);
    return { first: ms(first), done: ms(done) };
  },
  /** Ten tasks one after another, then the last six again: both apps hold eight. */
  async switch() {
    const app = await ready("bot");
    const pass = (from) => {
      const all = [];
      for (let n = from; n <= 10; n++) all.push(settled(drive(app, [watch("chat"), "sleep 100", click(`open${n}`), "sleep 1100"])).done ?? NaN);
      return spread(all.filter(Number.isFinite));
    };
    const row = { fresh: pass(1), again: pass(5) };
    await close(app);
    return row;
  },
  /** A key every 150 ms while a reply streams at thirty words a second. */
  async type() {
    const app = await ready("stream");
    drive(app, [click("composer"), "sleep 300"]);
    load("send", "stream", "stream 30 18");
    await sleep(2500);
    // Short of the composer's width, so no line wraps out of the watched part.
    const text = "the order page reads each row from a list the server keeps and the total moves";
    const { log, cpu } = await spent(app, [watch("composer_text"), "sleep 200", `type 150 ${text}`, "sleep 500"]);
    let shown;
    const waits = [];
    const waiting = [];
    for (const e of log) {
      if (e.what === "in") waiting.push(e.t);
      else if (e.what === "frame" && e.arg !== shown) {
        if (shown !== undefined) while (waiting.length) waits.push(e.t - waiting.shift());
        shown = e.arg;
      }
    }
    // The reply ends while it is on screen: left unread, its row moves the others.
    await sleep(9000);
    await close(app);
    return { key: spread(waits), frames: spread(gaps(log)), cpu };
  },
  scroll: () => scrolling("long", []),
  diff: () => scrolling("diff", ["key ctrl+e", "sleep 2500", ...P.diff_files.flatMap(([x, y]) => [`click ${x} ${y}`, "sleep 800"])]),
  /** Memory over the load, a sample a minute. */
  async soak() {
    const app = await ready("bot");
    const mb = [];
    for (let n = 0; n <= minutes; n++) {
      mb.push(Math.round(pss(pidsOf(app))));
      if (n < minutes) await sleep(60_000);
    }
    const last = await cost(app);
    await close(app);
    return { mb, cpu: last.cpu };
  },
};

async function scrolling(session, more) {
  const app = await ready(session);
  drive(app, [...more, `move ${P[session === "long" ? "middle" : "diff_middle"].join(" ")}`, "sleep 500"]);
  const way = session === "long" ? ["up", "down"] : ["down", "up"];
  const row = {};
  for (const dir of way) {
    const { log, cpu } = await spent(app, [`wheel ${dir} 250 16`]);
    row[dir] = { ...spread(gaps(log)), cpu };
    await sleep(500);
  }
  // Whether the panel is open outlives the app.
  if (session === "diff") drive(app, ["key ctrl+e", "sleep 500"]);
  await close(app);
  return row;
}

const results = {};
for (const scene of wanted) {
  if (!scenes[scene]) throw new Error(`no scene ${scene}: ${Object.keys(scenes).join(", ")}`);
  results[scene] = [];
  for (let n = 0; n < runs; n++) {
    const row = await scenes[scene](n);
    results[scene].push(row);
    console.log(scene, n + 1, JSON.stringify(row));
  }
}
if (out) fs.writeFileSync(out, JSON.stringify(results, null, 1));
process.exit(0);
