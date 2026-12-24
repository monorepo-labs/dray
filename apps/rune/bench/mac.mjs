#!/usr/bin/env node
// What an app costs on a Mac, where run.mjs cannot drive it: CPU and memory of
// every process it has, its web page's and its browser's too. Load it with
// bench/load.mjs first; bench/README.md has the whole order.
//
//   node bench/mac.mjs open <app binary>            starts it on the bench home
//   node bench/mac.mjs cost <label> [--secs 12]     what it spends now
//   node bench/mac.mjs soak [--minutes 15]          memory a minute, then CPU
//   node bench/mac.mjs close
//
// `--browser` on cost and soak: a page is open, and is counted. Without it a
// browser in the app is an error, so it can never slip into the numbers.

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { checkBrowser, processes, tree } from "./procs.mjs";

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
  if (path.basename(binary) !== "dray-rune" && fs.readFileSync(binary).includes(REAL_JOB)) {
    throw new Error(`this build names ${REAL_JOB}, and would stop this Mac's own Dray server: build it as bench/README.md says`);
  }
  if (!fs.existsSync(path.join(root, "data", "serve-port"))) throw new Error("start the load first: bench/load.mjs start");
  const before = new Set(webkit());
  const home = path.join(root, "home");
  const env = { ...process.env, HOME: home, DRAY_HOME: path.join(root, "data"), DRAY_NO_ANALYTICS: "1" };
  for (const name of ["DRAY_SESSION_ID", "DRAY_ENDPOINT"]) delete env[name];
  const log = fs.openSync(path.join(root, `${path.basename(binary)}.log`), "a");
  const child = spawn(binary, [], { env, detached: true, stdio: ["ignore", log, log] });
  child.unref();
  await sleep(6000);
  const page = webkit().filter((pid) => !before.has(pid));
  fs.writeFileSync(stateFile, JSON.stringify({ pid: child.pid, page, name: path.basename(binary) }));
  console.log(JSON.stringify({ app: child.pid, page }));
}

const held = () => JSON.parse(fs.readFileSync(stateFile, "utf8"));

function pids(app) {
  const own = checkBrowser(app.pid, root, browser);
  const alive = new Set(processes().map((p) => p.pid));
  if (!alive.has(app.pid)) throw new Error("the app is not running");
  return [...new Set([...tree(app.pid).map((p) => p.pid), ...app.page, ...own])].filter((p) => alive.has(p));
}

/** CPU seconds since each process began: `[[dd-]hh:]mm:ss.cc`. */
function seconds(of) {
  const out = execFileSync("ps", ["-o", "time=", "-p", of.join(",")], { encoding: "utf8" });
  return out.trim().split("\n").reduce((sum, t) => sum + t.trim().split(/[-:]/).reduce((s, n, i, all) => s * (i === 1 && all.length === 4 ? 24 : 60) + Number(n), 0), 0);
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

async function cost(app) {
  const of = pids(app);
  const [t, a] = [performance.now(), seconds(of)];
  await sleep(secs * 1000);
  const cpu = +(((seconds(of) - a) / ((performance.now() - t) / 1000)) * 100).toFixed(1);
  // One opened or shut midway was counted for part of the time only.
  checkBrowser(app.pid, root, browser);
  return { app: app.name, cpu, mb: memory(of), processes: of.length, browser };
}

const verbs = {
  open,
  async cost() {
    console.log(JSON.stringify({ label: arg ?? "", ...(await cost(held())) }));
  },
  async soak() {
    const mb = [];
    for (let n = 0; n <= minutes; n++) {
      mb.push(memory(pids(held())));
      if (n < minutes) await sleep(60_000);
    }
    console.log(JSON.stringify({ label: "soak", mb, ...(await cost(held())) }));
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
