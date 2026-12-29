#!/usr/bin/env node
// The load both desktop apps are measured under: a Dray home seeded with long
// chats, a long diff, a bot and its hidden tasks, a server over it, and a
// scripted `claude` (bench/claude) behind every task. No model is called.
//
//   node bench/load.mjs start --server <dray|dray-serve> [--home DIR] [--busy 80]
//   node bench/load.mjs busy 80            set the first so many hidden tasks working
//   node bench/load.mjs send stream "stream 30 60"
//   node bench/load.mjs rate               events a second, over 5 s
//   node bench/load.mjs stop
//
// Every start puts the chats back as they were seeded, or each run would type into
// a longer one than the last.
// The home defaults to ~/.dray-bench. Its `home/` is the HOME of the server and
// of the apps, so nothing of the reader's own is read or written.

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { benchEnv, serverPid } from "./procs.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const option = (name, or) => {
  const at = argv.indexOf(name);
  return at < 0 ? or : argv.splice(at, 2)[1];
};
const root = path.resolve(option("--home", path.join(os.homedir(), ".dray-bench")));
const server = option("--server");
const busy = Number(option("--busy", 0));
if (root === path.join(os.homedir(), ".dray")) throw new Error("that is this machine's own Dray home");
const home = path.join(root, "home");
const data = path.join(root, "data");
const repo = path.join(root, "acme");
const pidFile = path.join(root, "server.pid");

export const TASKS = 80;
const id = (kind, n) => `be${kind}${n.toString(16).padStart(5, "0")}-0000-4000-8000-${n.toString(16).padStart(12, "0")}`;
const BOT = id("0", 0xb07);
const NAMED = { bot: id("1", 1), long: id("2", 1), diff: id("3", 1), stream: id("4", 1) };
const task = (n) => id("a", n);
const open = (n) => id("5", n);

const write = (file, text) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
};
const json = (file, value) => write(file, JSON.stringify(value, null, 2));

// The same text every time, so two runs draw the same pages.
let state = 7;
const rand = (n) => ((state = (state * 48271) % 2147483647), state % n);
const WORDS = "the order page reads each row from a list that the server keeps and the total moves when one of them changes so nothing else has to be drawn again while the export runs".split(" ");
const words = (n) => Array.from({ length: n }, () => WORDS[rand(WORDS.length)]).join(" ");
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const code = (n) => Array.from({ length: n }, (_, i) => `  const row${i} = await load("${words(2)}", { page: ${rand(90)}, size: rows.length });`).join("\n");

function prose(n) {
  const parts = [`${cap(words(40))}. See \`src/orders.ts\` and **${words(3)}**.`];
  if (n % 3 === 0) parts.push(Array.from({ length: 5 }, () => `- ${words(10)}`).join("\n"));
  if (n % 5 === 0) parts.push("```ts\n" + code(12) + "\n```");
  if (n % 11 === 0) parts.push("| Part | Rows | Time |\n|---|---|---|\n" + Array.from({ length: 6 }, () => `| ${words(2)} | ${rand(900)} | ${rand(90)} ms |`).join("\n"));
  return parts.join("\n\n");
}

/** Turns of a prompt, prose and four tool calls: eleven events each. */
function turns(count) {
  const out = [];
  for (let n = 0; n < count; n++) {
    out.push({ type: "user_message", text: `${cap(words(14))}?`, images: [], issues: [], baseline: null, queued: false, from: null, cwd: null });
    for (let k = 0; k < 2; k++) {
      out.push({ type: "assistant_text", block: null, text: prose(n * 2 + k) });
      const calls = [
        ["Bash", "shell", { command: `pnpm test orders-${n}`, description: cap(words(4)) }, Array.from({ length: 30 }, (_, i) => `ok ${i} - ${words(8)}`).join("\n")],
        ["Edit", "file_edit", { file_path: `${repo}/src/part${rand(12)}.ts`, old_string: code(4), new_string: code(6) }, "The file has been updated."],
      ];
      for (const [name, toolType, input, text] of calls) {
        const callId = `toolu_${n}_${k}_${name}`;
        out.push({ type: "tool_call_started", callId, name, toolType, input, rawInput: null, title: null });
        out.push({ type: "tool_call_completed", callId, result: { text, isError: false, structured: null, exitCode: null, durationMs: 900, images: [] } });
      }
    }
    out.push({ type: "turn_completed", status: "success", stopReason: null, finalText: null, usage: null, durationMs: 42_000 });
  }
  return out;
}

function session(sessionId, title, minutes, payloads, more = {}) {
  const end = Date.now() - minutes * 60_000;
  const at = (seq) => new Date(end - (payloads.length - seq) * 1000).toISOString();
  const events = payloads.map((payload, seq) => ({
    id: `${sessionId.slice(0, 8)}-${sessionId.slice(-4)}-4000-9000-${seq.toString(16).padStart(12, "0")}`,
    sessionId, harness: "claude_code", seq, ts: at(seq), turnId: null, subagent: null, payload,
  }));
  write(path.join(data, "sessions", `${sessionId}.jsonl`), events.map((e) => JSON.stringify(e) + "\n").join(""));
  return {
    sessionId, harness: "claude_code", cwd: repo, projectPath: repo, branch: "main", worktreeName: null, title, titleLocked: true,
    model: "haiku", effort: "low", permissionMode: "auto", fast: false, status: "idle", issues: [], parentSessionId: null,
    created: at(-60), modified: at(payloads.length), archived: false, pinned: false, hidden: false, aside: false, continueOff: false, ...more,
  };
}

const git = (...args) => execFileSync("git", ["-C", repo, "-c", "user.name=Bench", "-c", "user.email=bench@example.com", ...args], { encoding: "utf8", env: { ...benchEnv(root), GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" } }).trim();

/** Twelve files and the trees either side of a change to most of their lines. */
function project() {
  fs.mkdirSync(repo, { recursive: true });
  git("init", "-q", "-b", "main");
  const files = (salt) => {
    for (let f = 0; f < 12; f++) {
      const lines = Array.from({ length: 700 }, (_, i) => `  const row${i} = await load("part ${f} row ${i}", { page: ${i % (salt ? 3 : 2) ? i : i + salt} });`);
      write(path.join(repo, "src", `part${f}.ts`), `export async function part${f}() {\n${lines.join("\n")}\n}\n`);
    }
  };
  files(0);
  git("add", "-A");
  git("commit", "-q", "-m", "Start");
  const baseline = git("write-tree");
  files(1000);
  git("add", "-A");
  const head = git("write-tree");
  git("commit", "-q", "-m", "Move the pages");
  return { baseline, head };
}

function seed() {
  fs.mkdirSync(home, { recursive: true });
  const trees = project();
  const botDir = path.join(data, "bots", BOT);
  write(path.join(botDir, "AGENTS.md"), "Developer for acme.\n");
  fs.mkdirSync(path.join(botDir, "memory"), { recursive: true });
  const changed = turns(3);
  changed.findLast((p) => p.type === "user_message").baseline = trees.baseline;
  changed.at(-1).head = trees.head;
  json(path.join(data, "bots.json"), [{ id: BOT, name: "Bench Bot", path: fs.realpathSync(botDir), created: new Date().toISOString(), avatar: { shape: "nub", hue: 30 } }]);
  json(path.join(data, "projects.json"), [{ path: fs.realpathSync(repo), name: "acme", lastSelected: new Date().toISOString() }]);
  json(path.join(data, "sessions", "index.json"), [
    session(NAMED.bot, "Bench Bot", 1, turns(12), { cwd: fs.realpathSync(botDir), projectPath: fs.realpathSync(botDir), branch: null }),
    session(NAMED.stream, "Stream a reply", 10, turns(2)),
    session(NAMED.long, "Long chat", 20, turns(330)),
    session(NAMED.diff, "Long diff", 30, changed),
    ...Array.from({ length: 10 }, (_, n) => session(open(n), `Open task ${n + 1}`, 40 + n * 10, turns(18))),
    ...Array.from({ length: TASKS }, (_, n) => session(task(n), `Busy task ${n + 1}`, 200 + n, turns(1), { parentSessionId: NAMED.bot, hidden: true })),
  ]);
}

/** Both apps past the welcome, sign-in and what's new, and no snow in late December. */
async function settle() {
  const versionIn = (dir) => JSON.parse(fs.readFileSync(path.join(dir, "tauri.conf.json"), "utf8")).version;
  const version = versionIn(path.join(HERE, "../../desktop/src-tauri"));
  const own = fs.readFileSync(path.join(HERE, "../VERSION"), "utf8").trim();
  // The React app comes from a checkout of its own: <src-tauri>/target/release/dray.
  let theirs = version;
  try { theirs = versionIn(path.resolve(path.dirname(server), "../..")); } catch {}
  const flags = { "dray.signInSkipped": "1", "dray.onboarded": "1" };
  const mac = process.platform === "darwin";
  // The server's own copy, which it goes by until an app connects.
  json(path.join(data, "settings.json"), { auto_update_agents: false });
  // On a Mac either app's very first window is full screen. One frame for both, in physical pixels.
  const frame = { x: 240, y: 100, width: 2400, height: 1600, maximized: false, fullscreen: false };
  json(path.join(data, "rune-ui.json"), { ...flags, "ade.changelogSeen": version, "ade.changelogSeenOwn": own, "dray.holidayMode": false, "ade.autoUpdateAgents": false, ...(mac && { window: { ...frame, scale: 2 } }) });
  if (mac) json(path.join(home, "Library/Application Support/com.yogesh.dray.bench/.window-state.json"), { main: { ...frame, prev_x: 0, prev_y: 0, visible: true, decorated: true } });
  Object.assign(flags, { "ade.changelogSeen": JSON.stringify(theirs), "dray.holidayMode": "false", "ade.autoUpdateAgents": "false" });
  if (process.platform !== "linux") return;
  // Where WebKitGTK keeps the page's `localStorage`: text as UTF-16.
  const { DatabaseSync } = await import("node:sqlite");
  const file = path.join(home, ".local/share/com.yogesh.dray/localstorage/tauri_localhost_0.localstorage");
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const db = new DatabaseSync(file);
  db.exec("CREATE TABLE IF NOT EXISTS ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)");
  const put = db.prepare("INSERT INTO ItemTable VALUES (?, ?)");
  for (const [key, value] of Object.entries(flags)) put.run(key, Buffer.from(value, "utf16le"));
  db.close();
}

/** One connection: `call` asks, `heard` counts what the server says unasked. */
async function connect() {
  const port = Number(fs.readFileSync(path.join(data, "serve-port"), "utf8").split("\n")[0]);
  const token = fs.readFileSync(path.join(data, "serve-token"), "utf8").trim();
  const ws = new WebSocket(`ws://127.0.0.1:${port}`);
  const waiting = new Map();
  const heard = { events: 0, bytes: 0 };
  let next = 0;
  await new Promise((up, down) => {
    ws.onclose = () => {
      const gone = new Error("the server closed the connection");
      down(gone);
      for (const done of waiting.values()) done(gone);
    };
    ws.onopen = () => ws.send(JSON.stringify({ v: 1, token }));
    ws.onerror = () => down(new Error("no server"));
    ws.onmessage = ({ data }) => {
      const text = typeof data === "string" ? data : "";
      const frame = text ? JSON.parse(text) : {};
      if ("v" in frame) return up();
      if ("event" in frame) return void (heard.events++, (heard.bytes += text.length));
      const done = waiting.get(frame.id);
      waiting.delete(frame.id);
      done?.("err" in frame ? new Error(JSON.stringify(frame.err)) : frame.ok);
    };
  });
  const call = (cmd, args = {}) =>
    new Promise((ok, fail) => {
      waiting.set(++next, (r) => (r instanceof Error ? fail(r) : ok(r)));
      ws.send(JSON.stringify({ id: next, cmd, args }));
    });
  return { call, heard, close: () => ws.close() };
}

const send = (wire, sessionId, prompt, cwd = repo) =>
  wire.call("send_msg", {
    sessionId, prompt, attachmentPaths: [], harness: "claude_code", model: "haiku", effort: "low", permissionMode: "auto", fast: false,
    cwd, branch: null, useWorktree: false, worktreeName: null, isNewSession: false,
  });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const portFile = path.join(data, "serve-port");
/** Says the home is the bench's own, whose chats a start may delete. */
const mark = path.join(root, "set-up");

async function start() {
  if (!server) throw new Error("name the server: --server <dray|dray-serve>");
  if (serverPid(root)) throw new Error(`already running on ${root}`);
  // The window helpers are built into a new home before its first start.
  const has = fs.existsSync(root) ? fs.readdirSync(root).filter((f) => !["xbench", "macwin"].includes(f)) : [];
  if (has.length && !fs.existsSync(mark)) throw new Error(`${root} holds other things (${has.slice(0, 3).join(", ")}): name an empty folder`);
  write(mark, "");
  // The bots go whole, so the server makes its own again, whose row the clicks count on.
  for (const old of [path.join(data, "sessions"), path.join(data, "queued"), path.join(data, "bots"), repo]) fs.rmSync(old, { recursive: true, force: true });
  seed();
  await settle();
  fs.rmSync(portFile, { force: true });
  const log = fs.openSync(path.join(root, "server.log"), "a");
  const env = benchEnv(root);
  const app = !path.basename(server).startsWith("dray-serve");
  const binary = path.resolve(server);
  const child = spawn(binary, app ? ["--serve"] : ["--port", "0"], { env, detached: true, stdio: ["ignore", log, log] });
  fs.writeFileSync(pidFile, `${child.pid}\n${binary}`);
  child.unref();
  for (let n = 0; n < 100 && !fs.existsSync(portFile); n++) await sleep(100);
  if (!fs.existsSync(portFile)) throw new Error(`the server did not come up: see ${path.join(root, "server.log")}`);
  await sleep(300);
  if (busy) await work(busy);
  console.log(JSON.stringify({ root, home, data, server: child.pid }));
}

async function work(count) {
  if (!(count <= TASKS)) throw new Error(`there are ${TASKS} hidden tasks`);
  const wire = await connect();
  for (let n = 0; n < count; n += 8) await Promise.all(Array.from({ length: Math.min(8, count - n) }, (_, k) => send(wire, task(n + k), "Keep working.")));
  wire.close();
}

async function rate() {
  const wire = await connect();
  await sleep(500);
  Object.assign(wire.heard, { events: 0, bytes: 0 });
  await sleep(5000);
  console.log(`${Math.round(wire.heard.events / 5)} events/s, ${Math.round(wire.heard.bytes / 5120)} KB/s`);
  wire.close();
}

async function stop() {
  const pid = serverPid(root);
  if (pid) process.kill(pid);
  for (let n = 0; n < 300 && serverPid(root); n++) await sleep(100);
  if (serverPid(root)) throw new Error(`the server (${pid}) has not stopped after 30 s`);
  for (const file of [pidFile, portFile]) fs.rmSync(file, { force: true });
}

const verbs = {
  start,
  stop,
  rate,
  busy: () => work(Number(argv[1] ?? TASKS)),
  send: async () => {
    const wire = await connect();
    await send(wire, NAMED[argv[1]] ?? argv[1], argv[2]);
    wire.close();
  },
};
if (!verbs[argv[0]]) throw new Error(`one of: ${Object.keys(verbs).join(", ")}`);
await verbs[argv[0]]();
process.exit(0);
