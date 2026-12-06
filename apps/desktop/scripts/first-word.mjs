// Times a new thread's first word through a running `dray-serve`: send_msg on a
// new session to the first streamed text delta, ADEMark's "First word".
//
//   DRAY_HOME=/tmp/fw-home dray-serve --port 7317 &
//   DRAY_HOME=/tmp/fw-home node scripts/first-word.mjs --runs 8 --model haiku --effort low
//
// Flags: --runs N, --warmup N (discarded first runs), --gap S (seconds between
// runs, so a warm agent can be ready as it would be between real threads),
// --model, --effort, --harness, --cwd DIR (a project; a throwaway repo by
// default), --prewarm (ask for a warm agent before each run, as the new-task
// composer does on open), --json FILE (raw rows). Each run's session is
// deleted after its turn.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const flags = Object.fromEntries(
  process.argv.slice(2).reduce((pairs, arg, i, all) => {
    const value = all[i + 1];
    if (arg.startsWith("--")) pairs.push([arg.slice(2), value === undefined || value.startsWith("--") ? "1" : value]);
    return pairs;
  }, []),
);
const runs = Number(flags.runs ?? 5);
const warmup = Number(flags.warmup ?? 1);
const gap = Number(flags.gap ?? 8);
const harness = flags.harness ?? "claude_code";
const model = flags.model ?? "haiku";
const effort = flags.effort ?? null;

const home = process.env.DRAY_HOME;
if (!home) throw new Error("set DRAY_HOME to the server's data directory");
const url = process.env.DRAY_SERVER ?? "ws://127.0.0.1:7317";
const token = readFileSync(join(home, "serve-token"), "utf8").trim();

let cwd = flags.cwd;
if (!cwd) {
  cwd = mkdtempSync(join(tmpdir(), "dray-first-word-"));
  execFileSync("git", ["init", "-q", cwd]);
  execFileSync("git", ["-C", cwd, "commit", "-q", "--allow-empty", "-m", "init"]);
}

const ws = new WebSocket(url);
const pending = new Map();
let next = 0;
const call = (cmd, args = {}) =>
  new Promise((resolve, reject) => {
    const id = ++next;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, cmd, args }));
  });

// Per session: the marks a run fills in as frames arrive.
const runsById = new Map();

ws.onmessage = ({ data }) => {
  const frame = JSON.parse(data);
  if ("v" in frame || ("err" in frame && !("id" in frame))) {
    if (frame.err) throw new Error(`refused: ${frame.err}`);
    return main().catch((e) => {
      console.error(e);
      process.exit(1);
    });
  }
  if ("id" in frame) {
    const p = pending.get(frame.id);
    pending.delete(frame.id);
    return "err" in frame ? p.reject(new Error(JSON.stringify(frame.err))) : p.resolve(frame.ok);
  }
  if (frame.event !== "agent_event") return;
  const run = runsById.get(frame.payload.sessionId);
  if (!run) return;
  const now = performance.now();
  const payload = frame.payload.payload ?? {};
  run.firstEvent ??= now;
  if (payload.type === "model_request_started") run.request ??= now;
  if (payload.type === "delta" && payload.text) run.firstWord ??= now;
  if (payload.type === "turn_completed") run.done(payload);
};
ws.onopen = () => ws.send(JSON.stringify({ v: 1, token }));
ws.onerror = (e) => {
  console.error("socket error", e.message ?? e);
  process.exit(1);
};

const sleep = (s) => new Promise((r) => setTimeout(r, s * 1000));

async function once() {
  const sessionId = crypto.randomUUID();
  const run = {};
  const finished = new Promise((resolve) => (run.done = resolve));
  runsById.set(sessionId, run);
  const sent = performance.now();
  await call("send_msg", {
    sessionId,
    prompt: "Reply with exactly the word pong and nothing else.",
    attachmentPaths: [],
    harness,
    model,
    effort,
    permissionMode: "auto",
    fast: false,
    cwd,
    branch: null,
    useWorktree: false,
    worktreeName: null,
    isNewSession: true,
  });
  const replied = performance.now();
  const timeout = sleep(120).then(() => "timeout");
  if ((await Promise.race([finished, timeout])) === "timeout") throw new Error("turn timed out");
  await call("delete_session", { sessionId }).catch(() => {});
  const ms = (t) => (t === undefined ? null : Math.round(t - sent));
  return { reply: ms(replied), firstEvent: ms(run.firstEvent), request: ms(run.request), firstWord: ms(run.firstWord) };
}

const stats = (xs) => {
  const s = xs.filter((x) => x !== null).sort((a, b) => a - b);
  const at = (q) => s[Math.min(s.length - 1, Math.floor(q * s.length))];
  return { min: s[0], median: at(0.5), p90: at(0.9), max: s[s.length - 1] };
};

async function main() {
  await call("add_project", { path: cwd });
  console.log(
    `${harness} ${model}${effort ? ` ${effort}` : ""} in ${cwd}, ${runs} runs, ${gap}s apart${flags.prewarm ? ", prewarmed" : ""}`,
  );
  const rows = [];
  for (let i = 0; i < warmup + runs; i++) {
    if (flags.prewarm) {
      // A server from before the command has nothing to warm, and is timed cold.
      await call("prewarm_session", { harness, model, effort, permissionMode: "auto", fast: false, cwd }).catch(() => {});
    }
    await sleep(gap);
    const row = await once();
    const tag = i < warmup ? "warmup" : `run ${i - warmup + 1}`;
    console.log(`${tag.padEnd(7)} reply ${row.reply}ms  first event ${row.firstEvent}ms  request ${row.request}ms  first word ${row.firstWord}ms`);
    if (i >= warmup) rows.push(row);
  }
  for (const key of ["reply", "firstEvent", "request", "firstWord"]) {
    const { min, median, p90, max } = stats(rows.map((r) => r[key]));
    console.log(`${key.padEnd(10)} min ${min}  median ${median}  p90 ${p90}  max ${max}`);
  }
  if (flags.json) writeFileSync(flags.json, JSON.stringify(rows, null, 2));
  ws.close();
  process.exit(0);
}
