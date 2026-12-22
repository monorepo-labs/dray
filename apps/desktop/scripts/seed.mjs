#!/usr/bin/env node
// Seeds a dev server with ready test state, or takes it back out.
//
//   pnpm seed <scenario...>|all     write the scenario, restart the dev server
//   pnpm seed reset [--all]         remove seeded state (--all: every session, bot and machine)
//   pnpm seed ls                    list scenarios
//
// Docs: apps/desktop/docs/test-setups.md. Everything is written into the dev
// home's files, then the server is restarted so the desktop app, iOS and
// Android all read it again on reconnect. Seeded ids start with `5eed`, which
// is what reset finds them by.

import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import zlib from "node:zlib";
import os from "node:os";
import path from "node:path";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP = path.resolve(HERE, "..");
const HOME = os.homedir();

const SCENARIOS = {
  projects: "three projects, sessions with history: tool calls, an image, a failed turn, pinned and settled",
  bot: "a bot whose tasks are working, idle, done, waiting on you, asking a question, set aside and idle on subtasks, with replies, and a second bot asking it something with --ask",
  machines: "an unreachable machine, one turned off and a stopped Boat sandbox",
  pr: "a merge card in the bot's chat for the newest merged PR on monorepo-labs/dray, or the one --pr <number> names (needs gh)",
  pictures: "three chats full of 2880×1800 screenshots, 30 turns each: proof shots, markdown pictures read through read_file with galleries, and a bot's chat",
  gitlab: "a merge card in the bot's chat for the newest merged MR on --gitlab <host>/<group>/<project>, or your own open one with --gitlab-mr <iid> (needs glab)",
};

// ── arguments ────────────────────────────────────────────────────────────────

const argv = process.argv.slice(2);
const flag = (name) => {
  const i = argv.indexOf(name);
  if (i < 0) return undefined;
  argv.splice(i, 1);
  return true;
};
const option = (name) => {
  const i = argv.indexOf(name);
  if (i < 0) return undefined;
  const [, value] = argv.splice(i, 2);
  return value;
};

const home = path.resolve(option("--home") ?? defaultHome());
const noRestart = flag("--no-restart");
const wipeAll = flag("--all");
const gitlabProject = option("--gitlab");
const gitlabMr = option("--gitlab-mr");
const prNumber = option("--pr");
const command = argv[0];

if (!command || command === "ls" || command === "help" || command === "--help") {
  console.log("Usage: pnpm seed <scenario...>|all   |   pnpm seed reset [--all]\n");
  for (const [name, what] of Object.entries(SCENARIOS)) console.log(`  ${name.padEnd(9)} ${what}`);
  console.log(`\nHome: ${home}`);
  process.exit(0);
}

if (home === path.join(HOME, ".dray") && !flag("--force")) {
  fail("refusing to seed ~/.dray, the release app's home. Pass --home <dev home> or --force.");
}
if (!fs.existsSync(home)) fail(`no dev home at ${home}. Start the dev app first (pnpm tauri dev).`);

/** The home a dev build compiled here uses: `store::dev_home`. */
function defaultHome() {
  const root = gitTop(DESKTOP);
  const m = root.match(/[/\\]\.claude[/\\]worktrees[/\\]([^/\\]+)$/);
  return m ? path.join(HOME, ".dray-worktrees", m[1]) : path.join(HOME, ".dray-dev");
}

function sharesConfig(dir) {
  return dir === path.join(HOME, ".dray-dev") || dir.startsWith(path.join(HOME, ".dray-worktrees") + path.sep);
}

function gitTop(dir) {
  return execFileSync("git", ["-C", dir, "rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim();
}

function fail(why) {
  console.error(`seed: ${why}`);
  process.exit(1);
}

// ── files ────────────────────────────────────────────────────────────────────

const P = {
  index: path.join(home, "sessions", "index.json"),
  log: (id) => path.join(home, "sessions", `${id}.jsonl`),
  bots: path.join(home, "bots.json"),
  botDir: (id) => path.join(home, "bots", id),
  questions: path.join(home, "questions.json"),
  stalls: path.join(home, "stalls.json"),
  servers: path.join(home, "servers.json"),
  attachments: (id) => path.join(home, "attachments", id),
  seed: path.join(home, "seed"),
  // Projects live in the shared dev config dir (`store::config_dir`), which
  // only a dev build's own home shares; any other `--home` keeps its own.
  projects: path.join(sharesConfig(home) ? path.join(HOME, ".dray-dev") : home, "projects.json"),
};

const readJson = (file, fallback) => {
  try {
    const text = fs.readFileSync(file, "utf8");
    return text.trim() ? JSON.parse(text) : fallback;
  } catch {
    return fallback;
  }
};

/** Write-temp and rename, the way the server writes, so a reader never sees half a file. */
function writeJson(file, value) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.seed-${process.pid}`;
  fs.writeFileSync(tmp, JSON.stringify(value, null, 2));
  fs.renameSync(tmp, file);
}

const isSeed = (id) => typeof id === "string" && id.startsWith("5eed");

/** A fixed id per scenario and slot, so seeding twice replaces rather than doubles. */
const sid = (scenario, n) =>
  `5eed${scenario.toString(16).padStart(4, "0")}-0000-4000-8000-${n.toString(16).padStart(12, "0")}`;

/**
 * An event's id, fixed by its session and place. An open tab merges a reread
 * log by event id, so fresh ids on every seed drew each message twice.
 */
const eid = (sessionId, seq) => `${sessionId.slice(0, 8)}-${sessionId.slice(-4)}-4000-9000-${seq.toString(16).padStart(12, "0")}`;

// ── time ─────────────────────────────────────────────────────────────────────

const NOW = Date.now();
const ago = (minutes) => new Date(NOW - minutes * 60_000).toISOString();

// ── git repos for seeded projects ────────────────────────────────────────────

function git(cwd, ...args) {
  return execFileSync("git", ["-C", cwd, ...args], {
    encoding: "utf8",
    env: { ...process.env, GIT_AUTHOR_NAME: "Seed", GIT_AUTHOR_EMAIL: "seed@example.com", GIT_COMMITTER_NAME: "Seed", GIT_COMMITTER_EMAIL: "seed@example.com" },
  }).trim();
}

/** A small repo under `<home>/seed/projects`, made once. Answers its path. */
function ensureRepo(name, files, remote) {
  const dir = path.join(P.seed, "projects", name);
  if (!fs.existsSync(path.join(dir, ".git"))) {
    fs.mkdirSync(dir, { recursive: true });
    git(dir, "init", "-q", "-b", "main");
    for (const [file, text] of Object.entries(files)) {
      fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
      fs.writeFileSync(path.join(dir, file), text);
    }
    git(dir, "add", "-A");
    git(dir, "commit", "-q", "-m", "Initial commit");
    fs.appendFileSync(path.join(dir, "README.md"), "\nSeeded for Dray tests.\n");
    git(dir, "commit", "-q", "-am", "Note the seed");
    if (remote) git(dir, "remote", "add", "origin", remote);
  }
  return fs.realpathSync(dir);
}

const REPOS = {
  web: () =>
    ensureRepo("acme-web", {
      "README.md": "# acme-web\n\nThe storefront.\n",
      "src/theme.ts": "export const theme = { mode: 'light' as 'light' | 'dark' };\n",
      "src/login.test.ts": "test('logs in', async () => {\n  expect(await login('a', 'b')).toBe(true);\n});\n",
      "package.json": '{ "name": "acme-web", "private": true }\n',
    }),
  api: () =>
    ensureRepo("acme-api", {
      "README.md": "# acme-api\n",
      "src/limiter.rs": "pub struct Limiter { tokens: u32, per_sec: u32 }\n",
    }),
  notes: () => ensureRepo("notes", { "README.md": "# notes\n", "todo.md": "- [ ] ship it\n" }),
};

function attachProjects(paths) {
  const projects = readJson(P.projects, []);
  for (const p of paths) {
    if (projects.some((x) => x.path === p)) continue;
    projects.push({ path: p, name: path.basename(p), lastSelected: ago(0) });
  }
  writeJson(P.projects, projects);
}

// ── sessions ─────────────────────────────────────────────────────────────────

/**
 * Builds one session's log from a short script and answers it with its index
 * entry. `turns` items: `{ user }`, `{ say }`, `{ tool: [name, type, input, output] }`,
 * `{ done }` / `{ failed }`, plus raw `{ payload }` for anything else.
 */
function session({ id, title, cwd, project, harness = "claude_code", minutesAgo = 30, turns = [], ...rest }) {
  let seq = 0;
  let t = NOW - minutesAgo * 60_000 - turns.length * 20_000;
  const events = [];
  const push = (payload) => {
    t += 15_000;
    const ev = { id: eid(id, seq), sessionId: id, harness, seq: seq++, ts: new Date(t).toISOString(), turnId: null, subagent: null, payload };
    events.push(ev);
    return ev;
  };
  let lastText = null;
  let call = 0;
  for (const step of turns) {
    if (step.user !== undefined) {
      push({ type: "user_message", text: step.user, images: step.images ?? [], issues: [], baseline: null, queued: false, from: step.from ?? null, cwd: null, ...(step.replyTo ? { replyTo: step.replyTo } : {}), ...(step.kickoff ? { kickoff: true } : {}) });
    } else if (step.say !== undefined) {
      lastText = step.say;
      step.ref = push({ type: "assistant_text", block: null, text: step.say });
    } else if (step.tool) {
      const [name, toolType, input, output, isError] = step.tool;
      const callId = `toolu_5eed${String(++call).padStart(4, "0")}${id.slice(-6)}`;
      push({ type: "tool_call_started", callId, name, toolType, input, rawInput: null, title: null });
      if (output !== undefined) {
        push({ type: "tool_call_completed", callId, result: { text: output, isError: !!isError, structured: null, exitCode: null, durationMs: 900, images: [] } });
      }
    } else if (step.done) {
      push({ type: "turn_completed", status: "success", stopReason: null, finalText: lastText, usage: null, durationMs: 42_000 });
    } else if (step.failed) {
      push({ type: "turn_completed", status: "error", stopReason: null, finalText: step.failed, usage: null, durationMs: 3_000 });
    } else if (step.payload) {
      step.ref = push(step.payload);
    }
  }
  const item = {
    sessionId: id,
    harness,
    cwd,
    projectPath: project ?? cwd,
    branch: "branch" in rest ? rest.branch : "main",
    worktreeName: null,
    title,
    titleLocked: true,
    model: "haiku",
    effort: "low",
    permissionMode: "auto",
    fast: false,
    status: "idle",
    issues: [],
    parentSessionId: null,
    created: new Date(NOW - minutesAgo * 60_000 - turns.length * 20_000 - 60_000).toISOString(),
    modified: new Date(t).toISOString(),
    archived: false,
    pinned: false,
    hidden: false,
    aside: false,
    continueOff: false,
    ...rest,
  };
  return { item, events };
}

/** Writes sessions into the index and their logs, replacing earlier copies. */
function writeSessions(list) {
  const index = readJson(P.index, []).filter((x) => !list.some((s) => s.item.sessionId === x.sessionId));
  for (const { item, events } of list) {
    index.push(item);
    fs.mkdirSync(path.dirname(P.log(item.sessionId)), { recursive: true });
    fs.writeFileSync(P.log(item.sessionId), events.map((e) => JSON.stringify(e)).join("\n") + "\n");
    writeClaudeTranscript(item, events);
  }
  writeJson(P.index, index);
}

/** Where Claude Code files a conversation run in `cwd`. */
const claudeDir = (cwd) => path.join(HOME, ".claude", "projects", cwd.replace(/[^a-zA-Z0-9]/g, "-"));

/**
 * The same conversation as Claude Code's own transcript, text alone, so a send
 * to a seeded session resumes it rather than failing on "no conversation found".
 */
function writeClaudeTranscript(item, events) {
  if (item.harness !== "claude_code") return;
  const lines = [];
  let parent = null;
  for (const ev of events) {
    const p = ev.payload;
    const base = { parentUuid: parent, isSidechain: false, uuid: randomUUID(), timestamp: ev.ts, sessionId: item.sessionId, cwd: item.cwd, userType: "external", version: "2.1.300" };
    if (p.type === "user_message") {
      lines.push({ ...base, type: "user", message: { role: "user", content: p.text } });
    } else if (p.type === "assistant_text") {
      lines.push({ ...base, type: "assistant", message: { id: `msg_${base.uuid.slice(0, 8)}`, type: "message", role: "assistant", model: "claude-haiku-5-5", content: [{ type: "text", text: p.text }], stop_reason: "end_turn", stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } } });
    } else continue;
    parent = base.uuid;
  }
  if (!lines.length) return;
  const dir = claudeDir(item.cwd);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, `${item.sessionId}.jsonl`), lines.map((l) => JSON.stringify(l)).join("\n") + "\n");
}

/**
 * Marks each task's stall as already nudged, so the bot is never woken by one.
 * `pr` adds the fix nudges for that PR (stalls.rs `fixable`): an open one that
 * conflicts or fails had the bot's agent push to it, a real branch.
 */
function markNudged(items, pr) {
  const kept = readJson(P.stalls, { nudged: [], fixes: [] });
  kept.nudged ??= [];
  const fixes = pr
    ? ["has merge conflicts.", "has failing checks.", "is behind its base branch."].map((s) => `fix:PR #${pr} ${s}`)
    : [];
  if (pr) fixes.push(`fix:A review on PR #${pr} asked for changes.`);
  for (const it of items) {
    for (const said of ["waiting", "ready:1", ...fixes]) {
      const mark = `${it.sessionId}:${it.modified}:${said}`;
      if (!kept.nudged.includes(mark)) kept.nudged.push(mark);
    }
  }
  writeJson(P.stalls, kept);
}

function attachImage(sessionId) {
  const dir = P.attachments(sessionId);
  fs.mkdirSync(dir, { recursive: true });
  const to = path.join(dir, "screenshot.png");
  fs.copyFileSync(path.join(DESKTOP, "src-tauri", "icons", "icon.png"), to);
  return { path: to, url: null, mimeType: "image/png" };
}

// ── scenarios ────────────────────────────────────────────────────────────────

const BOT_ID = sid(2, 0xb07);
const CHAT_ID = sid(2, 1);
/// A second bot, which asks Seed Bot something with `--ask` and is answered.
const OPS_ID = sid(2, 0xb08);
const OPS_CHAT = sid(2, 2);

function seedProjects() {
  const web = REPOS.web();
  const api = REPOS.api();
  const notes = REPOS.notes();
  attachProjects([web, api, notes]);

  const dark = sid(1, 1);
  const shot = attachImage(dark);
  writeSessions([
    session({
      id: dark, title: "Add a dark mode toggle", cwd: web, minutesAgo: 5, status: "completed",
      turns: [
        { user: "Add a dark mode toggle to the header. Screenshot attached of where it should go.", images: [shot] },
        { say: "I'll look at how the theme is set up first." },
        { tool: ["Read", "file_read", { file_path: `${web}/src/theme.ts` }, "export const theme = { mode: 'light' as 'light' | 'dark' };"] },
        { tool: ["Edit", "file_edit", { file_path: `${web}/src/theme.ts`, old_string: "mode: 'light'", new_string: "mode: readSaved() ?? 'light'" }, "The file has been updated."] },
        { tool: ["Bash", "shell", { command: "pnpm test", description: "Run the tests" }, "✓ 12 passed (1.2s)"] },
        { say: "Added the toggle. The theme now reads the saved mode on load, and the 12 tests pass.\n\n- `src/theme.ts`: reads the saved mode\n- Header: new toggle button" },
        { done: true },
      ],
    }),
    session({
      id: sid(1, 2), title: "Fix the flaky login test", cwd: web, minutesAgo: 40,
      turns: [
        { user: "The login test fails about one run in five. Find out why." },
        { tool: ["Bash", "shell", { command: "for i in $(seq 10); do pnpm test login; done", description: "Run the login test ten times" }, "2 of 10 runs failed: timeout after 5000ms", true] },
        { say: "It times out waiting on the session cookie. The test doesn't await the login call before asserting." },
        { done: true },
        { user: "Fix it and rerun." },
        { failed: "API Error: Overloaded. Try again in a moment." },
      ],
    }),
    session({
      id: sid(1, 3), title: "Explain the rate limiter", cwd: api, minutesAgo: 90, pinned: true,
      turns: [
        { user: "How does the rate limiter work?" },
        { tool: ["Grep", "search", { pattern: "struct Limiter", path: api }, "src/limiter.rs:1"] },
        { say: "It's a token bucket:\n\n```rust\npub struct Limiter { tokens: u32, per_sec: u32 }\n```\n\nEach request takes a token; `per_sec` tokens come back every second." },
        { done: true },
      ],
    }),
    session({
      id: sid(1, 4), title: "Tidy the todo list", cwd: notes, minutesAgo: 600, archived: true,
      turns: [{ user: "Tick off what's done in todo.md." }, { say: "Done, one item ticked." }, { done: true }],
    }),
    // Idle on a hidden tester it started, which has no row of its own.
    session({
      id: sid(1, 5), title: "Fix the login redirect", cwd: web, minutesAgo: 3,
      turns: [
        { user: "Logging in drops the ?next= page. Fix it and have it tested." },
        { say: "Fixed in `login.tsx`. A tester is checking it now." },
        { done: true },
      ],
    }),
    session({
      id: sid(1, 6), title: "Test the login redirect", cwd: web, minutesAgo: 1, parentSessionId: sid(1, 5), hidden: true, seedWorking: true,
      turns: [
        { user: "Log in from /orders?page=2 and check you land back there." },
        { tool: ["Bash", "shell", { command: "pnpm e2e login", description: "Run the login tests" }] },
      ],
    }),
  ]);
  return "projects acme-web, acme-api, notes; 5 sessions (one unread, one failed turn, one pinned, one settled, one idle on a hidden working tester)";
}

const OPS_QUESTION = "Is 1.4 ready to tag?";
const OPS_ANSWER = "Not yet: CSV export is still in progress. Dependencies and release notes are done.";

function seedBot() {
  const web = REPOS.web();
  attachProjects([web]);

  const dir = P.botDir(BOT_ID);
  fs.mkdirSync(path.join(dir, "memory"), { recursive: true });
  fs.mkdirSync(path.join(dir, "docs"), { recursive: true });
  fs.writeFileSync(path.join(dir, "AGENTS.md"), "Developer for acme-web.\n\nYou start tasks for the reader's requests and report back.\n");
  fs.writeFileSync(path.join(dir, ".gitignore"), "/CLAUDE.md\n");
  const botPath = fs.realpathSync(dir);
  const opsDir = P.botDir(OPS_ID);
  fs.mkdirSync(path.join(opsDir, "memory"), { recursive: true });
  fs.writeFileSync(path.join(opsDir, "AGENTS.md"), "Release manager for acme-web.\n");
  fs.writeFileSync(path.join(opsDir, ".gitignore"), "/CLAUDE.md\n");
  const opsPath = fs.realpathSync(opsDir);
  const bots = readJson(P.bots, []).filter((b) => b.id !== BOT_ID && b.id !== OPS_ID);
  bots.push({ id: BOT_ID, name: "Seed Bot", path: botPath, created: ago(600), avatar: { shape: "nub", hue: 30 } });
  bots.push({ id: OPS_ID, name: "Ops Bot", path: opsPath, created: ago(500), avatar: { shape: "hexagon", hue: 200 } });
  writeJson(P.bots, bots);

  const task = (n, title, minutesAgo, turns, extra = {}) =>
    session({ id: sid(2, 0x100 + n), title, cwd: web, minutesAgo, parentSessionId: CHAT_ID, hidden: true, branch: `worktree-seed-${n}`, turns, ...extra });

  const working = task(1, "Add CSV export", 1, [
    { user: "Add a CSV export button to the orders page." },
    { say: "Looking at the orders page." },
    { tool: ["Read", "file_read", { file_path: `${web}/src/orders.tsx` }, "export function Orders() {}"] },
    { tool: ["Bash", "shell", { command: "pnpm test orders", description: "Run the orders tests" }] },
  ], { seedWorking: true });
  const idle = task(2, "Bump dependencies", 60, [
    { user: "Bump the minor versions of every dependency." },
    { tool: ["Bash", "shell", { command: "pnpm up", description: "Update dependencies" }, "Updated 14 packages"] },
    { say: "Bumped 14 packages, tests pass." },
    { done: true },
  ]);
  const unread = task(3, "Write release notes", 20, [
    { user: "Write release notes for 1.4." },
    { say: "Release notes are in `RELEASE.md`: three features, five fixes." },
    { done: true },
  ], { status: "completed" });
  const waiting = task(4, "Pick a logo", 30, [
    { user: "Make three logo options for the footer." },
    { say: "Three options are in `docs/logos/`. Which one should I use?" },
    { done: true },
  ]);
  waiting.item.need = { text: "Pick one of the three logos in docs/logos/", at: ago(1) };
  const asking = task(5, "Choose a database", 25, [
    { user: "Set up a database for orders." },
    { say: "Postgres or SQLite? Postgres scales, SQLite needs no server." },
    { done: true },
    // A later message, or the question is the latest one, on screen already, and held back from the card.
    { user: "Draft the orders table first." },
    { say: "Drafted the orders table in `schema.sql`. Still need your pick of database." },
    { done: true },
  ]);
  const aside = task(6, "Try a new font", 300, [
    { user: "Try Inter as the body font." },
    { say: "Switched to Inter on a branch." },
    { done: true },
  ], { aside: true });
  // Tasks idle on helpers of their own, which hang under the task, not the bot.
  const reviewing = task(7, "Review the checkout flow", 8, [
    { user: "Review the checkout flow and get it tested." },
    { say: "Started two testers on it. I'll review once they report." },
    { done: true },
  ]);
  const migrating = task(8, "Migrate the orders API", 40, [
    { user: "Move the orders API to v2." },
    { say: "Migrated. A checker is looking over the result." },
    { done: true },
  ]);
  const helper = (n, parent, title, minutesAgo, turns, extra = {}) =>
    session({ id: sid(2, 0x100 + n), title, cwd: web, minutesAgo, parentSessionId: parent.item.sessionId, hidden: true, branch: null, turns, ...extra });
  const testing = helper(9, reviewing, "Test the checkout flow", 1, [
    { user: "Click through checkout with a test card and report what breaks." },
    { tool: ["Bash", "shell", { command: "pnpm e2e checkout", description: "Run the checkout tests" }] },
  ], { seedWorking: true });
  const mobile = helper(10, reviewing, "Check checkout on mobile", 6, [
    { user: "Check the checkout flow at a phone's width." },
    { say: "Checkout works at 390px. The coupon field wraps under the button." },
    { done: true },
  ]);
  const checking = helper(11, migrating, "Check the v2 migration", 35, [
    { user: "Look over the orders API v2 migration." },
    { say: "Every v1 route has a v2 twin and the tests pass." },
    { done: true },
  ]);
  const tasks = [working, idle, unread, waiting, asking, aside, reviewing, migrating, testing, mobile, checking];

  const said = (text) => ({ say: text });
  const started = (t) => ({ payload: { type: "task_started", taskId: t.item.sessionId, title: t.item.title } });
  const report = (t, text) => ({ user: `[message from the Dray session "${t.item.title}" (${t.item.sessionId})]\n\n${text}`, from: { sessionId: t.item.sessionId, title: t.item.title } });
  const greeting = said("Hi, I'm Seed Bot. I run tasks on acme-web and report back here.");
  const ask = { user: "Bump the deps, write the 1.4 release notes and add CSV export." };
  const kicked = said("On it. Three tasks started.");
  const chatTurns = [
    { user: "You are Seed Bot. Say hello.", kickoff: true },
    greeting,
    { done: true },
    ask,
    kicked,
    started(idle), started(unread), started(working), started(waiting), started(asking), started(aside), started(reviewing), started(migrating),
    { done: true },
    report(idle, "Bumped 14 packages, tests pass."),
    said("Dependencies are bumped, 14 packages, and the tests pass."),
    { done: true },
    report(unread, "Release notes are in RELEASE.md."),
    said("Release notes for 1.4 are ready in `RELEASE.md`."),
    { done: true },
    // Ops Bot asks with `--ask`: the turn's last words go back to it, drawn "Replied to".
    {
      user: `[message from the Dray bot "Ops Bot" (${OPS_CHAT}); it asks for an answer: end your turn with it, written for that bot, and Dray passes it back]\n\n${OPS_QUESTION}`,
      from: { sessionId: OPS_CHAT, title: "Ops Bot", machine: null, botId: OPS_ID, chain: sid(2, 0xc4a), hop: 1, ask: true },
    },
    said(OPS_ANSWER),
    { done: true },
  ];
  const chat = session({ id: CHAT_ID, title: "Seed Bot", cwd: botPath, project: botPath, minutesAgo: 2, branch: null, turns: chatTurns });
  // A reply quoting the bot's message and its reaction to it, added once the ids exist.
  const quoted = kicked.ref;
  chat.events.push(
    ev(chat, { type: "user_message", text: "Great, and keep the export columns the same as the PDF.", images: [], issues: [], baseline: null, queued: false, from: null, cwd: null, replyTo: { eventId: quoted.id, text: quoted.payload.text } }),
  );
  const reply = chat.events.at(-1);
  chat.events.push(ev(chat, { type: "reaction", messageId: reply.id, emoji: "👍" }));
  chat.events.push(ev(chat, { type: "assistant_text", block: null, text: "Got it, same columns as the PDF. I'll tell the export task." }));
  chat.events.push(ev(chat, { type: "turn_completed", status: "success", stopReason: null, finalText: "Got it, same columns as the PDF. I'll tell the export task.", usage: null, durationMs: 4000 }));
  chat.item.modified = chat.events.at(-1).ts;

  const opsChat = session({
    id: OPS_CHAT, title: "Ops Bot", cwd: opsPath, project: opsPath, minutesAgo: 4, branch: null,
    turns: [
      { user: "Check with Seed Bot whether 1.4 is ready to tag." },
      { tool: ["Bash", "shell", { command: `dray bot send --ask "Seed Bot" "${OPS_QUESTION}"` }, `Sent to bot "Seed Bot" (${BOT_ID}). Its answer comes back to you.`] },
      said("Asked Seed Bot. I'll tell you once it answers."),
      { done: true },
      {
        user: `[reply from the Dray bot "Seed Bot" (${CHAT_ID}) to your question, passed back by Dray; it needs no answer]\n\n${OPS_ANSWER}`,
        from: { sessionId: CHAT_ID, title: "Seed Bot", machine: null, botId: BOT_ID, chain: sid(2, 0xc4a), hop: 2, reply: true },
      },
      said("Not yet: Seed Bot says CSV export is still in progress. I'll hold the tag."),
      { done: true },
    ],
  });

  writeSessions([chat, opsChat, ...tasks]);
  markNudged(tasks.map((t) => t.item));

  const questions = readJson(P.questions, { open: [] });
  questions.open = (questions.open ?? []).filter((q) => !isSeed(q.id));
  const askedIn = asking.events.find((e) => e.payload.type === "assistant_text" && e.payload.text.startsWith("Postgres"));
  questions.open.push(
    { id: sid(2, 0x201), sessionId: asking.item.sessionId, text: "Postgres or SQLite for the orders database?", context: askedIn.payload.text, eventId: askedIn.id, requestId: null, source: "filed", askedAt: askedIn.ts },
    { id: sid(2, 0x202), sessionId: CHAT_ID, text: "Should release notes go out with the 1.4 tag?", context: "Release notes for 1.4 are ready. Should they go out with the 1.4 tag?", eventId: null, requestId: null, source: "detected", askedAt: ago(3) },
  );
  writeJson(P.questions, questions);

  return "bot Seed Bot: 8 tasks (working, idle, done unread, waiting on you, open question, set aside, two idle on subtasks: one working, one idle), replies and a reaction; Ops Bot asking it with --ask";
}

/** Appends one event after a scripted log, numbered on from it. */
function ev(s, payload) {
  const last = s.events.at(-1);
  return { id: eid(s.item.sessionId, last.seq + 1), sessionId: s.item.sessionId, harness: s.item.harness, seq: last.seq + 1, ts: new Date(Date.parse(last.ts) + 15_000).toISOString(), turnId: null, subagent: null, payload };
}

function seedMachines() {
  fs.mkdirSync(path.join(P.seed, "bin"), { recursive: true });
  const fake = path.join(P.seed, "bin", "boat");
  // Read by a dev build ahead of the real boat (`binpath::boat`).
  fs.writeFileSync(
    fake,
    `#!/bin/sh
# Written by scripts/seed.mjs. Answers for seeded sandboxes; hands the rest to the real boat.
case "$1:$2" in
  info:${STOPPED_BOAT}) echo '{"sandbox":{"id":"${STOPPED_BOAT}","state":"stopped","name":"seed-sandbox"}}'; exit 0 ;;
  resume:${STOPPED_BOAT}|stop:${STOPPED_BOAT}) echo '{"error":"a seeded sandbox has no machine behind it"}'; exit 1 ;;
esac
for real in "$HOME/.ascii/bin/boat" $(command -v -a boat 2>/dev/null); do
  [ "$real" != "$0" ] && [ -x "$real" ] && exec "$real" "$@"
done
echo '{"error":"boat is not installed"}'; exit 1
`,
  );
  fs.chmodSync(fake, 0o755);

  const servers = readJson(P.servers, []).filter((s) => !isSeed(s.id));
  servers.push(
    { id: sid(3, 1), name: "Seed VPS (unreachable)", url: "ws://127.0.0.1:9/" },
    { id: sid(3, 2), name: "Seed box (off)", url: "ws://127.0.0.1:9/", off: true },
    { id: sid(3, 3), name: "Seed Boat (stopped)", url: "", ssh: { dest: "user@127.0.0.1", port: 9 }, boat: { id: STOPPED_BOAT, endpoint: "127.0.0.1:9" }, os: "linux" },
  );
  writeJson(P.servers, servers);
  return "machines: unreachable VPS, a machine turned off, a stopped Boat sandbox";
}
const STOPPED_BOAT = "bx_seedstpd";

function seedPr() {
  if (!readJson(P.bots, []).some((b) => b.id === BOT_ID)) seedBot();
  if (prNumber && !/^\d+$/.test(prNumber)) fail("--pr takes a pull request number");
  const fields = "number,headRefName,title,url";
  const gh = prNumber
    ? spawnSync("gh", ["pr", "view", prNumber, "--repo", "monorepo-labs/dray", "--json", fields], { encoding: "utf8" })
    : spawnSync("gh", ["pr", "list", "--repo", "monorepo-labs/dray", "--state", "merged", "--limit", "1", "--json", fields], { encoding: "utf8" });
  if (gh.status !== 0) {
    console.warn(`seed: pr skipped, gh could not read monorepo-labs/dray: ${gh.stderr.trim()}`);
    return "pr: skipped (gh unavailable)";
  }
  const pr = prNumber ? JSON.parse(gh.stdout) : JSON.parse(gh.stdout)[0];
  const repo = ensureRepo("dray", { "README.md": "# dray\n\nA stand-in checkout whose origin is monorepo-labs/dray, for its PRs.\n" }, "https://github.com/monorepo-labs/dray.git");
  attachProjects([repo]);

  const task = session({
    id: sid(4, 1), title: pr.title, cwd: repo, minutesAgo: 15, parentSessionId: CHAT_ID, hidden: true, branch: pr.headRefName,
    turns: [{ user: `Land ${pr.title}.` }, { say: `PR #${pr.number} is up.` }, { done: true }],
  });
  const card = { type: "merge_card", taskId: task.item.sessionId, title: pr.title, projectPath: repo, branch: pr.headRefName, number: pr.number, url: pr.url };
  postCard(task, card, `PR #${pr.number} is ready to land.`);
  return `pr: merge card for #${pr.number} (${pr.title}) in Seed Bot's chat`;
}

/** Puts `card` for `task` in Seed Bot's chat, replacing one seeded for it before. */
function postCard(task, card, said) {
  const chatLog = fs.readFileSync(P.log(CHAT_ID), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const index = readJson(P.index, []);
  const chat = { item: index.find((x) => x.sessionId === CHAT_ID), events: chatLog };
  const ours = (e) => ["merge_card", "task_started"].includes(e.payload.type) && e.payload.taskId === task.item.sessionId;
  chat.events = chat.events.filter((e) => !ours(e));
  chat.events.push(ev(chat, { type: "task_started", taskId: task.item.sessionId, title: card.title }));
  chat.events.push(ev(chat, { type: "assistant_text", block: null, text: said }));
  chat.events.push(ev(chat, card));
  chat.item.modified = chat.events.at(-1).ts;
  writeSessions([chat, task]);
  markNudged([task.item], card.number);
}

/**
 * A merge request's card, read live through `glab` like a PR's through `gh`.
 * The newest merged one by default, like `pr`, so the card carries no live
 * Merge button on a real project. `--gitlab-mr <iid>` seeds an open one to see
 * its pipeline and mergeability, and only one the signed-in glab user wrote:
 * its Merge merges for real, and never someone else's work.
 */
function seedGitlab() {
  if (!gitlabProject) return "gitlab: skipped (name a project: --gitlab <host>/<group>/<project>)";
  const [host, ...rest] = gitlabProject.split("/");
  if (!host || rest.length < 2) fail("--gitlab takes <host>/<group>/<project>");
  const fullPath = rest.join("/");
  const asked = gitlabMr ? gitlabMr.split(",") : [];
  if (asked.some((n) => !/^\d+$/.test(n))) fail("--gitlab-mr takes merge request numbers, comma-separated");
  // A GitLab on this machine is a throwaway one, where any MR may be merged.
  const local = /^(localhost|127\.0\.0\.1)(:\d+)?$/.test(host);
  if (!readJson(P.bots, []).some((b) => b.id === BOT_ID)) seedBot();
  const read = (route) => {
    const glab = spawnSync("glab", ["api", route], { encoding: "utf8", env: { ...process.env, GITLAB_HOST: host, GLAB_NO_PROMPT: "1" } });
    if (glab.status !== 0) {
      console.warn(`seed: gitlab skipped, glab could not read ${gitlabProject}: ${glab.stderr.trim()}`);
      return null;
    }
    return JSON.parse(glab.stdout);
  };
  const project = encodeURIComponent(fullPath);
  const mrs = [];
  if (asked.length) {
    const me = read("user");
    for (const n of asked) {
      const mr = me && read(`projects/${project}/merge_requests/${n}`);
      if (!mr) return "gitlab: skipped (glab unavailable)";
      if (mr.state !== "opened") return `gitlab: skipped (!${n} is ${mr.state}, not open)`;
      if (!local && mr.author?.username !== me.username) return `gitlab: skipped (!${n} is ${mr.author?.username}'s; seed only your own open MR)`;
      mrs.push(mr);
    }
    console.warn(`seed: each card's Merge button merges for real (${asked.map((n) => `!${n}`).join(", ")}).`);
  } else {
    const merged = read(`projects/${project}/merge_requests?state=merged&order_by=updated_at&per_page=1`);
    if (!merged) return "gitlab: skipped (glab unavailable)";
    if (!merged[0]) return `gitlab: skipped (${gitlabProject} has no merged merge request)`;
    mrs.push(merged[0]);
  }
  const name = rest.at(-1);
  // The origin GitLab itself names, so a plain-http local instance keeps http.
  const origin = new URL(mrs[0].web_url).origin;
  const repo = ensureRepo(`gitlab-${name}`, { "README.md": `# ${name}\n\nA stand-in checkout whose origin is ${gitlabProject}, for its merge requests.\n` }, `${origin}/${fullPath}.git`);
  attachProjects([repo]);
  const made = new Set();
  mrs.forEach((mr, i) => {
    // A worktree of the stand-in per MR, on its branch, so each task's own
    // HEAD names its MR as the row does.
    const cwd = i === 0 ? repo : `${repo}-mr-${mr.iid}`;
    if (i === 0) git(repo, "checkout", "-q", "-B", mr.source_branch);
    // Two MRs from one branch: `-B` refuses a branch another worktree has
    // checked out, so the second takes the branch as it is, forced.
    else if (!fs.existsSync(cwd)) {
      if (made.has(mr.source_branch)) git(repo, "worktree", "add", "-q", "-f", cwd, mr.source_branch);
      else git(repo, "worktree", "add", "-q", "-B", mr.source_branch, cwd);
    }
    made.add(mr.source_branch);
    const task = session({
      id: sid(5, i + 1), title: mr.title, cwd, project: repo, minutesAgo: 10 + i, parentSessionId: CHAT_ID, hidden: true, branch: mr.source_branch,
      turns: [{ user: `Land ${mr.title}.` }, { say: `MR !${mr.iid} is up.` }, { done: true }],
    });
    const card = { type: "merge_card", taskId: task.item.sessionId, title: mr.title, projectPath: repo, branch: mr.source_branch, number: mr.iid, url: mr.web_url };
    postCard(task, card, `MR !${mr.iid} is up for review.`);
  });
  return `gitlab: merge cards for ${mrs.map((mr) => `!${mr.iid}`).join(", ")} in Seed Bot's chat`;
}


// ── pictures ─────────────────────────────────────────────────────────────────

/** A seeded PRNG (mulberry32), so a picture is the same every seed. */
function rng(seed) {
  return () => {
    seed |= 0; seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const CRC = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
function crc(buf) { let c = -1; for (const b of buf) c = CRC[(c ^ b) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; }
function chunk(type, data) {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0); out.write(type, 4, "ascii"); data.copy(out, 8);
  out.writeUInt32BE(crc(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}
/**
 * A PNG that reads like a screenshot to the decoder and the wire: 2880×1800,
 * gradients, text-like runs and a noisy card, about 3MB. Numbered in its title
 * bar, so a tester can tell which one is on screen.
 */
function screenshotPng(n, W = 2880, H = 1800) {
  const rand = rng(n * 7919 + 1);
  const hue = (n * 47) % 360;
  const tint = [Math.round(128 + 100 * Math.cos(hue * Math.PI / 180)), Math.round(128 + 100 * Math.cos((hue - 120) * Math.PI / 180)), Math.round(128 + 100 * Math.cos((hue + 120) * Math.PI / 180))];
  const px = Buffer.alloc(W * H * 3);
  const c8 = (v) => (v < 0 ? 0 : v > 255 ? 255 : v | 0);
  const put = (x, y, r, g, b) => { const i = (y * W + x) * 3; px[i] = c8(r); px[i + 1] = c8(g); px[i + 2] = c8(b); };
  // Page: a soft gradient; a dark title bar; a sidebar; a "photo" card full of noise.
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    let r, g, b;
    if (y < 110) [r, g, b] = [34, 36, 40];
    else if (x < 520) [r, g, b] = [242, 243, 245];
    else { const t = y / H; r = 250 - 30 * t; g = 250 - 20 * t; b = 252 - 10 * t; }
    put(x, y, r, g, b);
  }
  const cx = 1700, cy = 300, cw = 1000, ch = 640;
  for (let y = cy; y < cy + ch; y++) for (let x = cx; x < cx + cw; x++) {
    const t = (x - cx) / cw, u = (y - cy) / ch;
    const noise = (rand() - 0.5) * 32;
    put(x, y, tint[0] * (1 - u) + 60 * t + noise, tint[1] * (1 - t) + 40 * u + noise, tint[2] * 0.6 + 80 * u * t + noise);
  }
  // Text: lines of dark dashes, words of random length.
  for (let line = 0; line < 30; line++) {
    const y0 = 200 + line * 50;
    if (y0 + 18 > H) break;
    let x = 600;
    const end = line > 1 && line < 15 ? 1640 : 2780;
    while (x < end) {
      const w = 20 + Math.floor(rand() * 120);
      if (x + w > end) break;
      for (let y = y0; y < y0 + 18; y++) for (let xx = x; xx < x + w; xx++) put(xx, y, 60 + rand() * 30, 62 + rand() * 30, 70 + rand() * 30);
      x += w + 14;
    }
  }
  for (let i = 0; i < 14; i++) for (let y = 160 + i * 70; y < 160 + i * 70 + 22; y++) for (let x = 40; x < 40 + 200 + ((i * 53) % 220); x++) put(x, y, 120, 124, 132);
  // Its number, big, in the title bar: a 3×5 font at 16px a cell.
  const FONT = ["111101101101111", "010110010010111", "111001111100111", "111001111001111", "101101111001001", "111100111001111", "111100111101111", "111001001001001", "111101111101111", "111101111001111"];
  [...String(n)].forEach((d, k) => {
    const glyph = FONT[+d];
    for (let gy = 0; gy < 5; gy++) for (let gx = 0; gx < 3; gx++) {
      if (glyph[gy * 3 + gx] !== "1") continue;
      for (let y = 15 + gy * 16; y < 15 + gy * 16 + 16; y++) for (let x = 40 + k * 64 + gx * 16; x < 40 + k * 64 + gx * 16 + 16; x++) put(x, y, 250, 250, 250);
    }
  });
  // Sub filter on every row.
  const raw = Buffer.alloc(H * (1 + W * 3));
  for (let y = 0; y < H; y++) {
    const o = y * (1 + W * 3); raw[o] = 1;
    for (let i = 0; i < W * 3; i++) raw[o + 1 + i] = (px[y * W * 3 + i] - (i >= 3 ? px[y * W * 3 + i - 3] : 0)) & 255;
  }
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(W, 0); ihdr.writeUInt32BE(H, 4); ihdr[8] = 8; ihdr[9] = 2;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw, { level: 6 })), chunk("IEND", Buffer.alloc(0))]);
}
const PICTURES = 30;
const recordings = () => path.join(home, "browser", "recordings", "5eedpics");

/** Writes picture `n` once, and links it under every other name it is drawn by. */
function picture(n, ...to) {
  const first = path.join(P.seed, "shots", `${String(n).padStart(2, "0")}.png`);
  if (!fs.existsSync(first)) {
    fs.mkdirSync(path.dirname(first), { recursive: true });
    fs.writeFileSync(first, screenshotPng(n));
  }
  for (const file of to) {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.rmSync(file, { force: true });
    fs.linkSync(first, file);
  }
  return to;
}

function seedPictures() {
  const web = REPOS.web();
  attachProjects([web]);
  const pad = (n) => String(n).padStart(2, "0");

  // Proof shots where `dray browser` keeps them, which the webview loads itself.
  const shotsId = sid(6, 1);
  const shots = [];
  for (let n = 1; n <= PICTURES; n++) {
    const [shot] = picture(n, path.join(recordings(), `a-${pad(n)}.png`));
    if (n % 6 === 0) {
      const [sent] = picture(n, path.join(P.attachments(shotsId), `sent-${pad(n)}.png`));
      shots.push({ user: `Step ${n}: here is what I see.`, images: [{ path: sent, url: null, mimeType: "image/png" }] });
    } else {
      shots.push({ user: `Step ${n}: check the page again.` });
    }
    if (n % 7 === 0) {
      const [read] = picture(n, path.join(P.attachments(shotsId), `read-${pad(n)}.png`));
      const callId = `toolu_5eedpic${pad(n)}`;
      shots.push(
        { payload: { type: "tool_call_started", callId, name: "Read", toolType: "file_read", input: { file_path: read }, rawInput: null, title: null } },
        { payload: { type: "tool_call_completed", callId, result: { text: "", isError: false, structured: null, exitCode: null, durationMs: 40, images: [{ path: read, url: null, mimeType: "image/png" }] } } },
      );
    }
    shots.push({ say: `Checked step ${n}. Screenshot: ${shot}` }, { done: true });
  }

  // Markdown pictures outside Dray's folders: refused by the asset protocol and
  // read through read_file, the costliest route. Two turns carry a row of three.
  const files = [];
  for (let n = 1; n <= PICTURES; n++) {
    const [one] = picture(n, path.join(P.seed, "files", `b-${pad(n)}.png`));
    files.push({ user: `Render step ${n}.` });
    if (n % 10 === 0) {
      const row = [1, 2, 3].map((k) => picture((n + k) % PICTURES + 1, path.join(P.seed, "files", `b-${pad(n)}-${k}.png`))[0]);
      files.push({ say: `Step ${n}, three views:\n\n${row.map((f, k) => `![view ${k + 1}](${f})`).join(" ")}\n\nAll three match.` });
    } else {
      files.push({ say: `Step ${n} rendered:\n\n![step ${n}](${one})\n\nLooks right.` });
    }
    files.push({ done: true });
  }

  const botId = sid(6, 0xb07);
  const chatId = sid(6, 3);
  const dir = P.botDir(botId);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "AGENTS.md"), "Tester for acme-web.\n\nYou check pages and send a screenshot of each.\n");
  fs.writeFileSync(path.join(dir, ".gitignore"), "/CLAUDE.md\n");
  const botPath = fs.realpathSync(dir);
  const bots = readJson(P.bots, []).filter((b) => b.id !== botId);
  bots.push({ id: botId, name: "Picture Bot", path: botPath, created: ago(600), avatar: { shape: "nub", hue: 200 } });
  writeJson(P.bots, bots);
  const chat = [];
  for (let n = 1; n <= PICTURES; n++) {
    const [shot] = picture(n, path.join(recordings(), `bot-${pad(n)}.png`));
    chat.push({ user: `How does page ${n} look?` }, { say: `Page ${n} looks right. Proof: ${shot}` }, { done: true });
  }

  writeSessions([
    session({ id: shotsId, title: "Pictures: proof shots", cwd: web, minutesAgo: 3, turns: shots }),
    session({ id: sid(6, 2), title: "Pictures: markdown files", cwd: web, minutesAgo: 4, turns: files }),
    session({ id: chatId, title: "Picture Bot", cwd: botPath, project: botPath, minutesAgo: 2, branch: null, turns: chat }),
  ]);
  return `pictures: three chats of ${PICTURES} turns, ${PICTURES} distinct 2880×1800 screenshots of about 3MB, linked under every name they are drawn by`;
}

const RUN = { projects: seedProjects, bot: seedBot, machines: seedMachines, pr: seedPr, gitlab: seedGitlab, pictures: seedPictures };

// ── reset ────────────────────────────────────────────────────────────────────

function reset() {
  const index = readJson(P.index, []);
  const gone = index.filter((x) => wipeAll || isSeed(x.sessionId));
  writeJson(P.index, index.filter((x) => !gone.includes(x)));
  for (const s of gone) {
    fs.rmSync(P.log(s.sessionId), { force: true });
    fs.rmSync(P.attachments(s.sessionId), { recursive: true, force: true });
    if (isSeed(s.sessionId)) fs.rmSync(path.join(claudeDir(s.cwd), `${s.sessionId}.jsonl`), { force: true });
  }
  const bots = readJson(P.bots, []);
  for (const b of bots.filter((b) => wipeAll || isSeed(b.id))) fs.rmSync(P.botDir(b.id), { recursive: true, force: true });
  if (wipeAll) {
    for (const f of [P.bots, P.questions, P.stalls, P.servers, path.join(home, "drafts.json")]) fs.rmSync(f, { force: true });
    fs.rmSync(path.join(home, "bots"), { recursive: true, force: true });
  } else {
    writeJson(P.bots, bots.filter((b) => !isSeed(b.id)));
    const q = readJson(P.questions, { open: [] });
    writeJson(P.questions, { ...q, open: (q.open ?? []).filter((x) => !isSeed(x.id) && !isSeed(x.sessionId)) });
    const k = readJson(P.stalls, { nudged: [], fixes: [] });
    writeJson(P.stalls, { ...k, nudged: (k.nudged ?? []).filter((m) => !isSeed(m)) });
    writeJson(P.servers, readJson(P.servers, []).filter((s) => !isSeed(s.id)));
  }
  const seedProjects = path.join(P.seed, "projects");
  writeJson(P.projects, readJson(P.projects, []).filter((p) => !p.path.startsWith(fs.existsSync(seedProjects) ? fs.realpathSync(seedProjects) : seedProjects)));
  fs.rmSync(P.seed, { recursive: true, force: true });
  fs.rmSync(recordings(), { recursive: true, force: true });
  return `reset: removed ${gone.length} session(s)${wipeAll ? ", every bot, question and machine" : " and every seeded bot, question and machine"}`;
}

// ── the server ───────────────────────────────────────────────────────────────

function setStatus(id, status) {
  const index = readJson(P.index, []);
  const item = index.find((x) => x.sessionId === id);
  if (!item) return;
  item.status = status;
  writeJson(P.index, index);
  // A rename to the same title makes the server re-read and re-emit the row.
  dray(["session", "rename", id, item.title]);
}

function dray(args) {
  const run = spawnSync("dray", args, { encoding: "utf8", env: { ...process.env, DRAY_ENDPOINT: path.join(home, "dray.sock") } });
  if (run.status !== 0) console.warn(`seed: dray ${args.join(" ")} failed: ${(run.stderr || run.stdout).trim()}`);
}

const serverPid = () => Number(fs.readFileSync(path.join(home, "serve-port"), "utf8").trim().split("\n")[2]) || null;

function answers(sock) {
  return new Promise((resolve) => {
    const c = net.connect(sock, () => (c.end(), resolve(true)));
    c.on("error", () => resolve(false));
  });
}

/**
 * Stops the dev server, which the dev app restarts at once; every client then
 * reconnects and reads the seeded files fresh, questions and stalls included.
 */
async function restart() {
  const before = serverPid();
  if (!before) return console.warn("seed: no dev server running; the state shows when it starts");
  try {
    process.kill(before, "SIGTERM");
  } catch {
    return console.warn(`seed: could not stop server ${before}`);
  }
  const sock = path.join(home, "dray.sock");
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, 300));
    let pid = null;
    try {
      pid = serverPid();
    } catch {}
    if (pid && pid !== before && (await answers(sock))) return;
  }
  console.warn("seed: the server did not come back within 30s. Is the dev app open? It restarts its server.");
}

// ── main ─────────────────────────────────────────────────────────────────────

const started = Date.now();
const said = [];
if (command === "reset") {
  said.push(reset());
} else {
  const names = command === "all" ? Object.keys(RUN) : argv;
  for (const name of names) if (!RUN[name]) fail(`no scenario "${name}". Try: ${Object.keys(RUN).join(", ")}, all`);
  // The bot scenario before pr, which adds to its chat.
  for (const name of Object.keys(RUN).filter((n) => names.includes(n))) said.push(RUN[name]());
}
if (!noRestart) await restart();
// A server start resets every in_progress to idle, so every run puts the
// seeded working tasks back, whichever scenario restarted it.
if (command !== "reset") for (const it of readJson(P.index, []).filter((x) => x.seedWorking && isSeed(x.sessionId))) setStatus(it.sessionId, "in_progress");
for (const line of said) console.log(`✓ ${line}`);
console.log(`  ${home} in ${((Date.now() - started) / 1000).toFixed(1)}s`);
