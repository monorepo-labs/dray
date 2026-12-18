// The whole app for public product screenshots of Pennant, a made-up
// invoicing SaaS: a Developer bot's chat open with its Tasks tab beside it —
// PRs ready to merge, one on checks, one merged, two working, one idle and one
// waiting on the reader — under Marketer and CEO bots of its own. Tauri's IPC
// is mocked and holds it all in the page, so it needs no server and draws the
// same every time. The approach and fakes are bots-video's.
//
//   /demo/product-shot.html            the Developer bot's page
//   /demo/product-shot.html?view=task  one of its tasks mid-turn, its PR in the panel
//   /demo/product-shot.html?view=automerge
//                                      the Auto merge video's story: the switch
//                                      goes on, a 👍 approves a task's work and
//                                      the bot lands its PR, and a thanks gets
//                                      a ❤️. → takes one step,
//                                      Space plays the rest, ← goes back one;
//                                      `&play` plays on load, `&step=<n>` opens
//                                      at step n, `&pace=` scales the pauses
//   /demo/product-shot.html?view=automerge2
//                                      the second Auto merge story, the switch
//                                      already on: two tasks report with proof,
//                                      a 👍 approves each, and the bot lands both
//                                      PRs as review passes, then the same ❤️.
//                                      Same keys and options
//   /demo/product-shot.html?view=questions
//                                      open questions: the bot asks two between
//                                      task updates, the chat moves on past
//                                      them, and both wait as ? rows in
//                                      Waiting on you; the reader answers the
//                                      first from its row's Reply, the bot 👍s
//                                      it, and the second stays. Same keys and
//                                      options
//   /demo/product-shot.html?view=onboarding
//                                      the new onboarding for the product
//                                      video, from the welcome to the bot's
//                                      chat; see productShotOnboarding.tsx.
//                                      Same keys and options
//   &lights=0                          no drawn traffic lights
//
// Browser full screen keeps the windowed layout, so the drawn lights keep
// their slot rather than landing on the sidebar.
//
// Shot at a 1440 × 900 viewport. The 2x copy is a 2880 × 1800 viewport at 200%
// zoom, applied after load: the zoom lays out the same page at twice the pixels.

import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import React from "react";
import ReactDOM from "react-dom/client";
import "streamdown/styles.css";

import type {
  AgentAvailability,
  AgentEvent,
  Bot,
  BotPreview,
  Model,
  PrDetail,
  PrMark,
  OpenQuestion,
  PullRequest,
  ReplyRef,
  SessionIndexItem,
} from "@/types/events";

const NOW = Date.now();
const QUERY = new URLSearchParams(location.search);
/// The webhooks task's own page, mid-turn; the bot's page otherwise.
const TASK_VIEW = QUERY.get("view") === "task";
/// The Auto merge stories, played on the bot's page.
const AUTOMERGE = QUERY.get("view") === "automerge" || QUERY.get("view") === "automerge2";
/// The second one, which opens with Auto merge already on.
const SECOND = QUERY.get("view") === "automerge2";
/// The open questions story, played on the bot's page.
const QUESTIONS = QUERY.get("view") === "questions";
/// Any scripted story, which the keys and URL options drive.
const STORY = AUTOMERGE || QUESTIONS;
const ago = (min: number) => new Date(NOW - min * 60_000).toISOString();

const REPO = "/Users/me/code/pennant";
/// Where `dray image add` files a task's proof screenshots, which the chat
/// draws where a reply names one. Served from `demo/product-shot/` by
/// `convertFileSrc` below: this page's own bot view at 1440 × 900, and
/// its task view cropped to the chat and PR panel.
const MEDIA = "/Users/me/.dray/browser/recordings/019a7d00-0000-7000-8000-0000000000aa";
const GITHUB = "https://github.com/acme/pennant";
const BOT: Bot = {
  id: "b0000101",
  name: "Developer",
  path: "/Users/me/.dray/bots/b0000101",
  created: ago(3 * 24 * 60),
  avatar: { shape: "round", hue: 250, colour: "blue" },
  // Off as the first story opens, so its merge card carries the switch.
  ...(AUTOMERGE ? { autoMerge: SECOND } : {}),
};

const MARKETER: Bot = {
  id: "b0000102",
  name: "Marketer",
  path: "/Users/me/.dray/bots/b0000102",
  created: ago(3 * 24 * 60 - 5),
  avatar: { shape: "triangle", hue: 145, colour: "green" },
};
const CEO: Bot = {
  id: "b0000103",
  name: "CEO",
  path: "/Users/me/.dray/bots/b0000103",
  created: ago(3 * 24 * 60 - 9),
  avatar: { shape: "brain", hue: 25, colour: "red" },
};
const BOTS = [BOT, MARKETER, CEO];

const id = (n: number) => `019a7d00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const CHAT = id(1);
const MARKETER_CHAT = id(2);
const CEO_CHAT = id(3);

function item(sessionId: string, title: string, more: Partial<SessionIndexItem>): SessionIndexItem {
  return {
    sessionId,
    harness: "claude_code",
    cwd: REPO,
    projectPath: REPO,
    branch: null,
    worktreeName: null,
    worktreeRemoved: false,
    title,
    titleLocked: false,
    model: "opus",
    effort: "high",
    permissionMode: "auto",
    fast: false,
    status: "idle",
    forkFrom: null,
    threadId: null,
    issues: [],
    parentSessionId: null,
    created: ago(600),
    modified: ago(600),
    archived: false,
    pinned: false,
    hidden: false,
    aside: false,
    continueOff: false,
    ...more,
  } as SessionIndexItem;
}

/// A task of the bot's: hidden, in a worktree of the repo, on its own branch.
const task = (n: number, title: string, more: Partial<SessionIndexItem> = {}) =>
  item(id(n), title, {
    cwd: `${REPO}/.claude/worktrees/task-${n}`,
    worktreeName: `task-${n}`,
    branch: `worktree-task-${n}`,
    parentSessionId: CHAT,
    hidden: true,
    ...more,
  });

// Tasks by session number, which is also what their branch is named after.
const WEBHOOKS = 11;
const CSV = 12;
const INVITES = 13;
const CHART = 14;
const DUE_DATES = 15;
const PRICING = 16;
const AUDIT = 17;
const PORTAL = 18;
const DOCS = 19;
const PDF = 20;

const TITLES: Record<number, string> = {
  [WEBHOOKS]: "Retry failed payments via Stripe webhooks",
  [CSV]: "Export invoices as CSV",
  [INVITES]: "Team invites by email",
  [CHART]: "Dashboard: monthly revenue chart",
  [DUE_DATES]: "Fix due dates across time zones",
  [PRICING]: "Pricing page: annual plans",
  [AUDIT]: "Audit log for invoice edits",
  [PORTAL]: "Dark mode for the customer portal",
  [DOCS]: "Move the docs to docs.pennant.app",
  [PDF]: "Fix the invoice PDF footer",
};

const PRICING_ASK = "Should the pricing toggle default to annual or monthly billing?";

const botChat = (bot: Bot, sessionId: string, more: Partial<SessionIndexItem>) =>
  item(sessionId, bot.name, { cwd: bot.path, projectPath: bot.path, created: bot.created, ...more });

const index: SessionIndexItem[] = QUESTIONS ? [
  botChat(BOT, CHAT, { modified: ago(60) }),
  botChat(MARKETER, MARKETER_CHAT, { modified: ago(1), status: "in_progress" }),
  botChat(CEO, CEO_CHAT, { modified: ago(26), status: "completed" }),
  task(PRICING, TITLES[PRICING], { created: ago(60), modified: ago(1), status: "in_progress" }),
  task(DOCS, TITLES[DOCS], { created: ago(60), modified: ago(1), status: "in_progress" }),
  task(AUDIT, TITLES[AUDIT], { created: ago(60), modified: ago(1), status: "in_progress" }),
  task(PORTAL, TITLES[PORTAL], { created: ago(60), modified: ago(1), status: "in_progress" }),
  task(DUE_DATES, TITLES[DUE_DATES], { created: ago(180), modified: ago(150) }),
] : SECOND ? [
  botChat(BOT, CHAT, { modified: ago(95) }),
  botChat(MARKETER, MARKETER_CHAT, { modified: ago(1), status: "in_progress" }),
  botChat(CEO, CEO_CHAT, { modified: ago(26), status: "completed" }),
  task(INVITES, TITLES[INVITES], { created: ago(95), modified: ago(1), status: "in_progress" }),
  task(WEBHOOKS, TITLES[WEBHOOKS], { created: ago(95), modified: ago(1), status: "in_progress" }),
  task(DUE_DATES, TITLES[DUE_DATES], { created: ago(205), modified: ago(150) }),
] : AUTOMERGE ? [
  botChat(BOT, CHAT, { modified: ago(20) }),
  botChat(MARKETER, MARKETER_CHAT, { modified: ago(1), status: "in_progress" }),
  botChat(CEO, CEO_CHAT, { modified: ago(26), status: "completed" }),
  task(INVITES, TITLES[INVITES], { created: ago(95), modified: ago(1), status: "in_progress" }),
  task(CSV, TITLES[CSV], { created: ago(95), modified: ago(20) }),
  task(DUE_DATES, TITLES[DUE_DATES], { created: ago(205), modified: ago(150) }),
] : [
  botChat(BOT, CHAT, { modified: ago(12) }),
  botChat(MARKETER, MARKETER_CHAT, { modified: ago(1), status: "in_progress" }),
  botChat(CEO, CEO_CHAT, { modified: ago(26), status: "completed" }),
  task(WEBHOOKS, TITLES[WEBHOOKS], TASK_VIEW ? { created: ago(240), modified: ago(1), status: "in_progress" } : { created: ago(240), modified: ago(18), status: "completed" }),
  task(CSV, TITLES[CSV], { created: ago(240), modified: ago(55) }),
  task(INVITES, TITLES[INVITES], { created: ago(240), modified: ago(1), status: "in_progress" }),
  task(CHART, TITLES[CHART], { created: ago(240), modified: ago(2), status: "in_progress" }),
  task(DUE_DATES, TITLES[DUE_DATES], { created: ago(205), modified: ago(150) }),
  task(PRICING, TITLES[PRICING], {
    created: ago(140),
    modified: ago(7),
    need: { text: PRICING_ASK, at: ago(6) },
  }),
  task(AUDIT, TITLES[AUDIT], { created: ago(140), modified: ago(9) }),
  task(PORTAL, TITLES[PORTAL], { created: ago(140), modified: ago(70) }),
];

const pr = (n: number, number: number, more: Partial<PrMark> = {}): PrMark => ({
  number,
  url: `${GITHUB}/pull/${number}`,
  headRefName: `worktree-task-${n}`,
  isDraft: false,
  state: "OPEN",
  checksState: "CLEAR",
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: null,
  ...more,
});

const marks: PrMark[] = SECOND || QUESTIONS ? [
  pr(DUE_DATES, 209, { state: "MERGED", mergeable: null, mergeStateStatus: null }),
] : AUTOMERGE ? [
  pr(DUE_DATES, 209, { state: "MERGED", mergeable: null, mergeStateStatus: null }),
  pr(CSV, 212),
] : [
  pr(DUE_DATES, 209, { state: "MERGED", mergeable: null, mergeStateStatus: null }),
  pr(CSV, 212),
  pr(WEBHOOKS, 214),
  pr(AUDIT, 217, { checksState: "RUNNING", mergeStateStatus: "BLOCKED" }),
];

// ── the chat ──────────────────────────────────────────────────────────────────

const logs = new Map<string, AgentEvent[]>([
  [CHAT, []],
  [MARKETER_CHAT, []],
  [CEO_CHAT, []],
]);
let seq = 0;

function event(sessionId: string, payload: object, ts: string): AgentEvent {
  const e = { id: `ev-${seq}`, sessionId, harness: "claude_code", seq: seq++, ts, turnId: null, subagent: null, payload } as AgentEvent;
  (logs.get(sessionId) ?? logs.set(sessionId, []).get(sessionId)!).push(e);
  return e;
}

const user = (text: string, from: object | null = null) =>
  ({ type: "user_message", text, images: [], issues: [], baseline: null, queued: false, from, cwd: null }) as const;
const say = (text: string) => ({ type: "assistant_text", block: null, text });
const done = () => ({
  type: "turn_completed",
  status: "success",
  stopReason: "end_turn",
  finalText: null,
  usage: null,
  durationMs: 9000,
  head: null,
  authFailed: false,
});

/// A `dray session new` and the id it prints, which the chat draws as a
/// "Started a new task" line.
function startTask(n: number) {
  const call = `call-new-${n}`;
  return [
    {
      type: "tool_call_started",
      callId: call,
      name: "Bash",
      toolType: "shell",
      input: { command: `dray session new --project ${REPO} --title "${TITLES[n]}" "$(cat <<'EOF'\n${TITLES[n]}.\nEOF\n)"` },
    },
    { type: "tool_call_completed", callId: call, result: { text: `${id(n)}\n`, isError: false, structured: null, exitCode: 0, durationMs: 800, images: [] } },
  ];
}

const report = (n: number, text: string) =>
  user(`[message from session "${TITLES[n]}" (${id(n)})]\n\n${text}`, { sessionId: id(n), title: TITLES[n], machine: null });

const mergeCard = (n: number, number: number) => ({
  type: "merge_card",
  taskId: id(n),
  title: TITLES[n],
  projectPath: REPO,
  branch: `worktree-task-${n}`,
  number,
  url: `${GITHUB}/pull/${number}`,
});

/// The Auto merge story's chat as it opens: the day's tasks, and the CSV one's
/// PR ready, its card last with the Auto merge switch under it.
function autoMergeHistory() {
  const log = (payload: object, min: number) => event(CHAT, payload, ago(min));

  log(user("A customer says due dates show a day early for anyone west of UTC. Can that go first?"), 205);
  subagent(205, "Explore", "Find where due dates are stored and read", { min: 203 });
  for (const p of startTask(DUE_DATES)) log(p, 205);
  log(done(), 205);
  log(report(DUE_DATES, "PR #209 is up."), 165);
  log(mergeCard(DUE_DATES, 209), 165);
  log(say("Due dates were stored at local midnight and read back in UTC. They're dates now, with a test per time zone."), 165);
  log(done(), 165);

  log(user("Merged. Next: CSV export on the invoices page, and team invites by email."), 95);
  subagent(95, "Explore", "Map how workspace members are stored", { min: 91 });
  for (const n of [CSV, INVITES]) for (const p of startTask(n)) log(p, 95);
  shell(95, "Bash", "vercel logs pennant-staging --follow", "Follow the staging logs");
  log(say("Both running. I'll bring each PR to you once it's green."), 95);
  log(done(), 95);

  log(report(CSV, "PR #212 is up."), 20);
  subagent(20, "general-purpose", "Export 10k test invoices to time the CSV", { min: 17 });
  log(say("CSV export is ready. One row per invoice, and your filters carry over."), 20);
  log(mergeCard(CSV, 212), 20);
  log(done(), 20);
  rebasing = subagent(6, "general-purpose", "Keep the CSV and invites branches rebased on main", {
    status: "Rebasing worktree-task-13 on main",
    tool: "Bash",
  });
  otherBots();
}

/// The second story's chat as it opens: the due dates fix landed, and the
/// invites and webhooks tasks running.
function secondHistory() {
  const log = (payload: object, min: number) => event(CHAT, payload, ago(min));

  log(user("A customer says due dates show a day early for anyone west of UTC. Can that go first?"), 205);
  subagent(205, "Explore", "Find where due dates are stored and read", { min: 203 });
  for (const p of startTask(DUE_DATES)) log(p, 205);
  log(done(), 205);
  log(report(DUE_DATES, "PR #209 is up."), 165);
  log(mergeCard(DUE_DATES, 209), 165);
  log(say("Due dates were stored at local midnight and read back in UTC. They're dates now, with a test per time zone."), 165);
  log(done(), 165);

  log(user("Merged. Next: team invites by email, and retry failed card payments off Stripe's webhooks."), 95);
  subagent(95, "Explore", "Map how workspace members are stored", { min: 91 });
  subagent(95, "Explore", "Map how invoices are created and paid", { min: 92 });
  for (const n of [INVITES, WEBHOOKS]) for (const p of startTask(n)) log(p, 95);
  shell(95, "Bash", "vercel logs pennant-staging --follow", "Follow the staging logs");
  log(say("Both running. Auto merge is on, so once you approve the work I'll land each PR when review passes."), 95);
  log(done(), 95);
  rebasing = subagent(6, "general-purpose", "Keep the invites and webhooks branches rebased on main", {
    status: "Rebasing worktree-task-13 on main",
    tool: "Bash",
  });
  otherBots();
}

// ── the bot's own runs ────────────────────────────────────────────────────────

/// What the bot's child still holds, for `live_state`: its running subagents
/// and shells, which the panel lists under the tasks.
const LIVE_TASKS: { taskId: string; taskType: string; description: string }[] = [];

/// Files an event as the subagent's own, under its spawning call, as the
/// mapper does.
function child(e: AgentEvent, call: string, label: string) {
  (e as { subagent: unknown }).subagent = { id: call, label };
}

const answered = (callId: string, text: string, ms = 1000) => ({
  type: "tool_call_completed",
  callId,
  result: { text, isError: false, structured: null, exitCode: null, durationMs: ms, images: [] },
});

/// A run of the bot's still going: its spawning call, task id and label, for
/// ending it mid-story.
type Run = { call: string; taskId: string; label: string };
/// The Auto merge stories' background subagent, which finishes as they end.
let rebasing: Run | undefined;

/// A subagent the bot sent off at `min` minutes ago: done at `end.min`, or
/// still going in the background on `end.status`. `at` is `ago`'s stand-in
/// for one sent live.
function subagent(
  min: number,
  kind: string,
  description: string,
  end: { min: number } | { status: string; tool: string },
  at: (min: number) => string = ago,
): Run | undefined {
  const call = `call-agent-${seq}`;
  const agentId = `a${String(seq).padStart(16, "0")}`;
  const prompt = `${description}. Report back what you find.`;
  event(CHAT, { type: "tool_call_started", callId: call, name: "Agent", toolType: "subagent_spawn", input: { description, prompt, subagent_type: kind } }, at(min));
  child(event(CHAT, { type: "subagent_started", agentId, label: kind, description, prompt }, at(min)), call, kind);
  if ("min" in end) {
    child(event(CHAT, { type: "subagent_completed", agentId, status: "completed", summary: null, usage: null }, at(end.min)), call, kind);
    event(CHAT, answered(call, "Done.", (min - end.min) * 60_000), at(end.min));
    return;
  }
  // Run in the background: the call answers at once and the run goes on.
  event(CHAT, answered(call, `Async agent launched successfully.\nagentId: ${agentId}`), at(min));
  child(event(CHAT, { type: "subagent_progress", agentId, description: end.status, lastTool: end.tool, usage: null }, at(Math.min(min, 1))), call, kind);
  LIVE_TASKS.push({ taskId: agentId, taskType: "local_agent", description });
  return { call, taskId: agentId, label: kind };
}

/// A shell the bot left running, `Bash` in the background or a `Monitor`.
function shell(min: number, name: "Bash" | "Monitor", command: string, description: string, at: (min: number) => string = ago): Run {
  const call = `call-shell-${seq}`;
  const taskId = `b${seq}x7k2`;
  const input = name === "Bash" ? { command, description, run_in_background: true } : { command, description };
  event(CHAT, { type: "tool_call_started", callId: call, name, toolType: "shell", input }, at(min));
  event(CHAT, answered(call, `Command running in background with ID: ${taskId}`), at(min));
  child(event(CHAT, { type: "subagent_started", agentId: taskId, label: "local_bash", description, prompt: null }, at(min)), call, "local_bash");
  LIVE_TASKS.push({ taskId, taskType: "local_bash", description });
  return { call, taskId, label: "local_bash" };
}

/// The open questions story's chat as it opens: the due dates fix in, and the
/// pricing and docs tasks running. Plain words and no PR numbers, for a public
/// video.
function questionsHistory() {
  const log = (payload: object, min: number) => event(CHAT, payload, ago(min));

  log(user("A customer says due dates show a day early for anyone west of UTC. Can that go first?"), 180);
  subagent(180, "Explore", "Find where due dates are stored and read", { min: 178 });
  for (const p of startTask(DUE_DATES)) log(p, 180);
  log(done(), 180);
  log(report(DUE_DATES, "Done. Due dates are stored as plain dates now, with a test per time zone."), 150);
  log(say("Due dates are fixed and merged. They were saved at local midnight and read back in UTC."), 150);
  log(done(), 150);

  log(user("Next: annual plans on the pricing page, an audit log on invoice edits, dark mode for the customer portal, and move the docs to their own site."), 60);
  subagent(60, "Plan", "Plan annual billing for the pricing page", { min: 55 });
  for (const n of [PRICING, AUDIT, PORTAL, DOCS]) for (const p of startTask(n)) log(p, 60);
  shell(60, "Bash", "vercel logs pennant-staging --follow", "Follow the staging logs");
  log(say("All four running. I'll check in as each one lands."), 60);
  log(done(), 60);
  otherBots();
}

function history() {
  if (QUESTIONS) return questionsHistory();
  if (SECOND) return secondHistory();
  if (AUTOMERGE) return autoMergeHistory();
  const log = (payload: object, min: number) => event(CHAT, payload, ago(min));

  log(
    user(
      "Today's list: retry failed card payments off Stripe's webhooks, CSV export on the invoices page, team invites by email, and a monthly revenue chart on the dashboard.",
    ),
    240,
  );
  subagent(240, "Explore", "Map how invoices are created and paid", { min: 236 });
  for (const n of [WEBHOOKS, CSV, INVITES, CHART]) for (const p of startTask(n)) log(p, 240);
  shell(240, "Bash", "stripe logs tail --filter-request-path /v1/invoices", "Tail Stripe's invoice logs");
  log(say("Four tasks running. I'll bring each PR to you once its checks pass."), 240);
  log(done(), 240);

  log(user("A customer says due dates show a day early for anyone west of UTC. Can that go first?"), 205);
  subagent(205, "Explore", "Find where due dates are stored and read", { min: 203 });
  for (const p of startTask(DUE_DATES)) log(p, 205);
  log(done(), 205);

  log(report(DUE_DATES, "PR #209 is up."), 165);
  log(mergeCard(DUE_DATES, 209), 165);
  log(say("Due dates were stored at local midnight and read back in UTC. They're dates now, with a test per time zone."), 165);
  log(done(), 165);

  log(
    user("Merged. Next: annual plans on the pricing page with two months free, an audit log on invoice edits, and dark mode for the customer portal."),
    140,
  );
  subagent(140, "Plan", "Plan annual billing for the pricing page", { min: 134 });
  for (const n of [PRICING, AUDIT, PORTAL]) for (const p of startTask(n)) log(p, 140);
  shell(140, "Monitor", "gh pr checks 217 --watch", "Watch CI on PR #217");
  log(done(), 140);

  log(report(CSV, "PR #212 is up."), 55);
  log(mergeCard(CSV, 212), 55);
  subagent(55, "general-purpose", "Export 10k test invoices to time the CSV", { min: 52 });
  log(say("CSV export is ready. One row per invoice, filters carry over, and a 10k-invoice account exports in under two seconds."), 55);
  log(done(), 55);

  log(report(WEBHOOKS, "PR #214 is up."), 18);
  log(mergeCard(WEBHOOKS, 214), 18);
  log(
    say(
      "Failed payments now retry on day 3 and day 7, and the customer gets an email with a link to update their card. Tested end to end with Stripe test clocks.",
    ),
    18,
  );
  log(done(), 18);

  log(user("Nice. I'll merge both once I've tried the CSV on staging."), 12);
  log(say("Sounds good. I'll keep both branches rebased on main until then."), 12);
  subagent(12, "general-purpose", "Keep the CSV and webhook branches rebased on main", {
    status: "Rebasing worktree-task-11 on origin/main",
    tool: "Bash",
  });
  subagent(9, "Explore", "Find invoice edits the audit log would miss", { status: "Reading app/invoices/[id]/actions.ts", tool: "Read" });
  shell(9, "Bash", "vercel logs pennant-staging --follow", "Follow the staging logs");
  log(done(), 9);
  otherBots();
}

/// The Marketer's and the CEO's chats, behind their sidebar rows.
function otherBots() {
  event(MARKETER_CHAT, user("Draft the launch email for annual plans and three posts for the week."), ago(30));
  event(
    MARKETER_CHAT,
    say('The email is in docs/annual-plans-email.md, subject "Two months of Pennant, on us". Writing the posts now.'),
    ago(4),
  );

  event(CEO_CHAT, user("Weekly numbers, please."), ago(40));
  event(
    CEO_CHAT,
    say("MRR is up 8% to $42.3k and churn fell to 2.1%. Failed payments cost $1.9k this month, which the Stripe retries should win back."),
    ago(26),
  );
  event(CEO_CHAT, done(), ago(26));
}
history();

// ── the webhooks task's own page ─────────────────────────────────────────────

/// A tool call and its answer, as the transcript draws one row.
function tool(name: string, toolType: string, input: object, text: string) {
  const call = `call-${name}-${seq}`;
  return [
    { type: "tool_call_started", callId: call, name, toolType, input },
    { type: "tool_call_completed", callId: call, result: { text, isError: false, structured: null, exitCode: 0, durationMs: 1200, images: [] } },
  ];
}

function webhooksLog() {
  const sid = id(WEBHOOKS);
  const tree = `${REPO}/.claude/worktrees/task-${WEBHOOKS}`;
  const log = (payload: object, min: number) => event(sid, payload, ago(min));
  const run = (min: number, ...calls: object[][]) => calls.flat().forEach((p) => log(p, min));
  log(
    user(
      "Retry failed card payments off Stripe's webhooks: retry on day 3 and day 7, and email the customer a link to update their card. Open a PR when it's green.",
      { sessionId: CHAT, title: BOT.name, machine: null, botId: BOT.id },
    ),
    240,
  );
  log(say("I'll start with how invoices handle a failed charge today."), 239);
  run(
    239,
    tool("Grep", "search", { pattern: "invoice.payment_failed", path: tree }, "src/billing/webhooks.ts\nsrc/billing/invoices.ts\n"),
    tool("Read", "file_read", { file_path: `${tree}/src/billing/webhooks.ts` }, ""),
  );
  log(say("Failed charges are logged and dropped, so nothing retries. I'll add a retry schedule and a dunning email."), 236);
  run(
    226,
    tool("Write", "file_edit", { file_path: `${tree}/src/billing/retries.ts`, content: "" }, ""),
    tool("Edit", "file_edit", { file_path: `${tree}/src/billing/webhooks.ts`, old_string: "", new_string: "" }, ""),
    tool("Write", "file_edit", { file_path: `${tree}/emails/payment-failed.tsx`, content: "" }, ""),
  );
  run(
    24,
    tool("Bash", "shell", { command: "pnpm test billing", description: "Run the billing tests" }, "Tests  38 passed (38)\n"),
    tool(
      "Bash",
      "shell",
      { command: "stripe test_helpers test_clocks advance --frozen-time +7d", description: "Advance the Stripe test clock a week" },
      "Advanced the test clock to day 7.\n",
    ),
    tool("Bash", "shell", { command: "gh pr create --fill", description: "Open the pull request" }, `${GITHUB}/pull/214\n`),
  );
  log(
    say(
      "PR #214 is up. Failed payments now retry on day 3 and day 7, and the customer gets an email with a link to update their card. Checked end to end with Stripe test clocks: both retries fired and the second one paid.",
    ),
    18,
  );
  log(done(), 18);
  if (!TASK_VIEW) return;

  // A follow-up from the bot, still running: its last command has no answer
  // yet, so the transcript draws the live turn.
  log(
    user("Before merge: add a Retry now button to the invoice page, so support can retry a failed payment by hand. Push it to the same PR.", {
      sessionId: CHAT,
      title: BOT.name,
      machine: null,
      botId: BOT.id,
    }),
    4,
  );
  log(say("Adding it to the payment panel on the invoice page, behind the same retry schedule."), 4);
  run(
    3,
    tool("Grep", "search", { pattern: "PaymentStatus", path: `${tree}/app/invoices` }, "app/invoices/[id]/PaymentPanel.tsx\n"),
    tool("Read", "file_read", { file_path: `${tree}/app/invoices/[id]/PaymentPanel.tsx`, offset: 40, limit: 60 }, ""),
    tool("Edit", "file_edit", { file_path: `${tree}/app/invoices/[id]/PaymentPanel.tsx`, old_string: "", new_string: "" }, ""),
    tool("Edit", "file_edit", { file_path: `${tree}/src/billing/retries.ts`, old_string: "", new_string: "" }, ""),
  );
  log(
    {
      type: "tool_call_started",
      callId: "call-live-test",
      name: "Bash",
      toolType: "shell",
      input: { command: "pnpm test billing invoices", description: "Run the billing and invoice tests" },
    },
    0,
  );
}
webhooksLog();

const ACTIONS_LOGO = "https://avatars.githubusercontent.com/in/15368?v=4";
const VERCEL_LOGO = "https://avatars.githubusercontent.com/in/8329?s=40&v=4";
const GREPTILE_LOGO = "https://avatars.githubusercontent.com/in/867647?v=4";

const WEBHOOKS_PR = {
  number: 214,
  title: TITLES[WEBHOOKS],
  url: `${GITHUB}/pull/214`,
  state: "OPEN",
  isDraft: false,
  author: "pennant-dev",
  baseRefName: "main",
  headRefName: `worktree-task-${WEBHOOKS}`,
  headRefExists: true,
  isCrossRepository: false,
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: "APPROVED",
  // Each app's own GitHub logo, as `checkSuite.app.logoUrl` and a status
  // context's `avatarUrl` hand it to the real panel (see pr_graphql.json).
  checks: [
    { name: "build", state: "success", url: null, workflow: "CI", avatar: ACTIONS_LOGO },
    { name: "test", state: "success", url: null, workflow: "CI", avatar: ACTIONS_LOGO },
    { name: "Vercel", state: "success", url: null, workflow: null, avatar: VERCEL_LOGO },
    { name: "Greptile Review", state: "success", url: null, workflow: null, avatar: GREPTILE_LOGO },
  ],
  comments: [
    {
      id: "c1",
      author: "maya-ops",
      avatar: null,
      body: "Tried it on staging with a declined test card. The day 3 retry landed and the email reads well. Ship it.",
      createdAt: ago(15),
      url: `${GITHUB}/pull/214#pullrequestreview-1`,
      kind: "approved",
      path: null,
      resolved: false,
      replies: [],
    },
  ],
  additions: 412,
  deletions: 38,
  changedFiles: 9,
  updatedAt: ago(15),
} as PullRequest;

const WEBHOOKS_DETAIL = {
  body:
    "Failed card payments were logged and dropped. This retries them off Stripe's `invoice.payment_failed` webhook.\n\n" +
    "- Retries on day 3 and day 7, then marks the invoice past due\n" +
    "- Emails the customer a link to update their card\n" +
    "- Idempotent: a replayed webhook never schedules twice\n\n" +
    "Tested end to end with Stripe test clocks.",
  createdAt: ago(19),
  authorAvatar: null,
  labels: [
    { name: "billing", color: "0e8a16" },
    { name: "payments", color: "1d76db" },
  ],
  reviewers: [{ name: "maya-ops", avatar: null, state: "approved" }],
} as PrDetail;

/// The pricing task's question, still open, so its row reads as waiting on you.
const ASK = {
  id: "ev-ask",
  sessionId: id(PRICING),
  harness: "claude_code",
  seq: 1,
  ts: ago(7),
  turnId: null,
  subagent: null,
  payload: {
    type: "questions_asked",
    requestId: "ask-pricing",
    toolUseId: "toolu-pricing",
    questions: [
      {
        question: PRICING_ASK,
        header: "Default plan",
        multiSelect: false,
        freeText: true,
        options: [
          { label: "Annual", description: "Lead with the two free months", preview: null },
          { label: "Monthly", description: "Lower first price on the page", preview: null },
        ],
      },
    ],
  },
} as unknown as AgentEvent;

function previews(ids: string[]): Record<string, BotPreview> {
  const out: Record<string, BotPreview> = {};
  for (const sid of ids) {
    const last = [...(logs.get(sid) ?? [])]
      .reverse()
      .find((e) => e.payload.type === "assistant_text" && e.payload.text.trim());
    out[sid] = { text: last?.payload.type === "assistant_text" ? last.payload.text : null, replies: sid === CEO_CHAT ? 1 : 0 };
  }
  return out;
}

// ── the mock ──────────────────────────────────────────────────────────────────

const MODELS: Model[] = [
  {
    id: "opus",
    label: "Opus 5.5",
    efforts: ["low", "medium", "high", "xhigh", "max"],
    defaultEffort: "high",
    arg: "opus",
    provider: "anthropic",
    acceptsImages: true,
    secondary: false,
    supportsFast: true,
  },
];

const AVAILABLE: AgentAvailability[] = [
  {
    harness: "claude_code",
    label: "Claude Code",
    available: true,
    reason: "",
    installCommand: null,
    docsUrl: null,
    loginCommand: "",
    loginHint: null,
    acp: null,
  },
];

/// The bot chat's open questions, which the server keeps and sends whole on
/// each change.
const openQuestions: OpenQuestion[] = [];

const questionsChanged = () => void emit("questions_changed", { sessionId: CHAT, questions: [...openQuestions] });

function closeQuestion(qid: string) {
  const at = openQuestions.findIndex((q) => q.id === qid);
  if (at < 0) return;
  openQuestions.splice(at, 1);
  questionsChanged();
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const find = (sid: string) => index.find((i) => i.sessionId === sid);

/// Appends to a log and sends it live, as the server does.
function live(sid: string, payload: object) {
  const e = event(sid, payload, new Date().toISOString());
  void emit("agent_event", e);
  return e;
}

async function answer(cmd: string, a: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
    case "list_bots":
      return BOTS;
    case "list_servers":
      return [];
    case "list_session_index_items":
      return index.filter((i) => !!a.archived === i.archived);
    case "session_index_item":
      return find(String(a.sessionId)) ?? null;
    case "get_session_by_id": {
      const found = find(String(a.sessionId));
      return found ? { ...found, events: logs.get(found.sessionId) ?? [], olderBefore: null } : null;
    }
    case "get_session_page":
      return { events: [], olderBefore: null };
    case "get_session_since":
      return [];
    case "bot_previews":
      return previews(a.sessionIds as string[]);
    case "pr_marks":
      return a.cwd === REPO ? marks : [];
    case "list_models":
      return MODELS;
    case "agent_availability":
      return AVAILABLE;
    case "list_branches":
      return { current: "main", branches: ["main"], defaultBase: "main", dirty: 0 };
    case "worktree_disposition":
      return { exists: false, changedFiles: 0, unpushedCommits: 0 };
    case "check_update":
    case "auto_merge_card":
    case "local_server":
      return null;
    case "nudge_bot":
      return true;
    case "merge_pr":
      return null;
    case "set_bot_auto_merge":
      BOT.autoMerge = !!a.on;
      return null;
    case "send_msg": {
      // As the server does: the prompt comes back as the session's own event,
      // and a reply to an open question closes it.
      const replyTo = a.replyTo as ReplyRef | undefined;
      setTimeout(() => {
        live(String(a.sessionId), { ...user(String(a.prompt)), ...(replyTo ? { replyTo } : {}) });
        if (replyTo?.questionId) closeQuestion(replyTo.questionId);
      }, 60);
      return { snapshot: null, queued: null, issues: [] };
    }
    case "open_questions":
      return [...openQuestions];
    case "dismiss_question":
      closeQuestion(String(a.id));
      return null;
    case "react_to_message":
      // As the server logs the reader's own: the badge is the whole of it.
      setTimeout(() => live(String(a.sessionId), { type: "reaction", messageId: a.messageId, emoji: a.emoji, byUser: true }), 60);
      return null;
    case "prs_for_branch":
      return a.branch === WEBHOOKS_PR.headRefName ? [WEBHOOKS_PR] : [];
    case "pr_detail":
      return a.number === WEBHOOKS_PR.number ? WEBHOOKS_DETAIL : null;
    case "browser_tabs":
    case "list_open_apps":
    case "list_projects":
    case "list_drafts":
    case "list_slash_commands":
    case "check_agent_updates":
    case "list_local_servers":
      return [];
    case "list_subagents":
      // Every finished run is in the loaded log already.
      return { runs: [], next: null };
    case "server_caches":
      return {};
    case "get_integrations":
      return { linear: null, github: null };
    default:
      // Writes the app makes in passing — selection, read marks, analytics.
      if (/^(set_|mark_|track_|notify_|warm_|reconnect_|watch_|island_|configure_|save_)/.test(cmd)) return null;
      console.info("[product-shot] nothing stubbed for", cmd, a);
      throw `demo: nothing stubbed for ${cmd}`;
  }
}

// The onboarding story is a page of its own, sharing only this URL: none of
// Pennant's world below is mounted for it.
if (QUERY.get("view") === "onboarding") {
  await import("./productShotOnboarding");
  await new Promise<never>(() => {});
}

// Shortcut hints as a Mac draws them (⌘, not Ctrl), whatever browser takes
// the shot. Before the app's modules load, which read it once.
Object.defineProperty(navigator, "platform", { get: () => "MacIntel" });
mockConvertFileSrc("macos");
// The proof screenshots are files in this page's folder.
const internals = (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (p: string) => string } }).__TAURI_INTERNALS__;
const assetSrc = internals.convertFileSrc;
internals.convertFileSrc = (path: string) =>
  path.startsWith(`${MEDIA}/`) ? `/demo/product-shot/${path.slice(MEDIA.length + 1)}` : assetSrc(path);
// Loaded ahead, so a reply's picture lands at its full height with the reply
// and the chat stays at the bottom, as it does for one already on disk.
if (AUTOMERGE) for (const name of ["bot-view.png", "task-view.png"]) new Image().src = `/demo/product-shot/${name}`;
mockIPC(
  async (cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    return cmd === "server_invoke"
      ? answer(String(a.cmd), (a.args ?? {}) as Record<string, unknown>)
      : answer(cmd, a);
  },
  { shouldMockEvents: true },
);

// A browser that never ran Dray would otherwise open on "What's new".
const realFetch = window.fetch;
window.fetch = (input, init) =>
  String(input instanceof Request ? input.url : input).endsWith("/changelog.json")
    ? Promise.resolve(new Response("[]", { headers: { "content-type": "application/json" } }))
    : realFetch(input, init);
// Stalls nudged or dismissed on an earlier load would change what the card
// draws. Only this page's own: the app on the same origin keeps its history.
const ours = (key: string) => key.startsWith(id(0).slice(0, 24));
for (const key of ["ade.nudgedStalls", "ade.dismissedStalls"]) {
  const kept = (JSON.parse(localStorage.getItem(key) ?? "[]") as string[]).filter((k) => !ours(k));
  localStorage.setItem(key, JSON.stringify(kept));
}
// The Auto merge switch is drawn only until it is first turned on, on this
// device, and the story turns it on every play.
if (AUTOMERGE) localStorage.removeItem("dray.autoMergeHintHidden");
// A browser's full screen reads to the app as the Mac's, which has no traffic
// lights and drops their slot, so the lights drawn below would sit on the
// sidebar. The page is a windowed Mac's whatever the browser does.
const matchMedia = window.matchMedia.bind(window);
window.matchMedia = (query: string) => matchMedia(/display-mode:\s*fullscreen/.test(query) ? "not all" : query);

// After the mock: the app's modules reach for Tauri as they load.
const { setMode, setTheme } = await import("@/hooks/useTheme");
const { default: App } = await import("@/App");
setTheme("default");
setMode("dark");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

// ── opening the bot ───────────────────────────────────────────────────────────

async function until<T>(get: () => T | null | undefined, ms = 20_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const found = get();
    if (found) return found;
    if (Date.now() > end) throw new Error("demo: timed out waiting");
    await sleep(50);
  }
}

const byText = (text: string, root: ParentNode = document) =>
  [...root.querySelectorAll<HTMLElement>("*")].find((el) => el.children.length === 0 && el.textContent?.trim() === text);

const row = await until(() => byText(BOT.name, document.querySelector("aside") ?? document));
const tasks = {
  id: "ev-tasks",
  sessionId: CHAT,
  harness: "claude_code",
  seq: seq++,
  ts: ago(1),
  turnId: null,
  subagent: null,
  payload: { type: "background_tasks_changed", tasks: [...LIVE_TASKS] },
};
void emit("live_state", { asks: STORY ? [] : [ASK], tasks: [tasks], secrets: [], questions: [] });
row.click();
// The dev strip (branch label, face switches) has no place in a product shot.
// A rule rather than an inline style, so the strip stays hidden through a remount.
const hideDev = document.createElement("style");
hideDev.textContent = "[data-dev-badge]{visibility:hidden}";
document.head.append(hideDev);
// macOS draws the traffic lights natively, so a page leaves their slot empty.
// `?lights=0` leaves it empty here too.
if (new URLSearchParams(location.search).get("lights") !== "0") {
  const lights = document.createElement("div");
  lights.style.cssText = "position:fixed;z-index:9999;left:13px;top:12px;display:flex;gap:8px;pointer-events:none";
  for (const [fill, rim] of [["#ff5f57", "#e2463f"], ["#febc2e", "#e1a116"], ["#28c840", "#14ae2b"]]) {
    const dot = document.createElement("span");
    dot.style.cssText = `width:12px;height:12px;border-radius:50%;background:${fill};box-shadow:inset 0 0 0 .5px ${rim}`;
    lights.append(dot);
  }
  document.body.append(lights);
}
await until(() => document.querySelector("[data-bot-chat]"));
await sleep(300);
if (!byText(TITLES[PORTAL], document.querySelector("aside:last-of-type") ?? document))
  (await until(() => document.querySelector<HTMLElement>('[aria-label="Toggle panel"]'))).click();
// The pricing task's question card stands for "waiting on you" in the chat;
// the stalled-tasks card above it would crowd the conversation off screen.
// The questions story opens with no card, so it skips the wait for one.
if (!QUESTIONS)
  (await until(() => document.querySelector<HTMLElement>('[data-bot-chat] [aria-label="Dismiss"]'), 3000).catch(() => null))?.click();
// Finished subagents fold under their heading; the shot shows them beside the running ones.
(await until(() => document.querySelector<HTMLElement>('[aria-label="Show completed subagents"]'), 3000).catch(() => null))?.click();

// The task's own page: opened from the bot's Tasks tab, its PR in the panel.
if (new URLSearchParams(location.search).get("view") === "task") {
  // The chat's merge card carries the same title; the panel's row is the one
  // furthest right.
  const inPanel = () =>
    [...document.querySelectorAll<HTMLElement>("*")]
      .filter((el) => el.children.length === 0 && el.textContent?.trim() === TITLES[WEBHOOKS])
      .sort((a, b) => b.getBoundingClientRect().left - a.getBoundingClientRect().left)[0];
  (await until(inPanel)).click();
  await until(() => !document.querySelector("[data-bot-chat]"));
  await sleep(500);
  const tab = await until(
    () => [...document.querySelectorAll<HTMLElement>("button, [role=tab]")].find((b) => b.textContent?.trim() === "PR"),
    5000,
  ).catch(() => null);
  tab?.click();
}

// ── the Auto merge story ──────────────────────────────────────────────────────

const PACE = Number(QUERY.get("pace") ?? 1);
/// 0 while jumping to a step, which plays it at once and draws no pointer.
let pace = PACE;
const beat = (ms: number) => (pace ? sleep(ms * pace) : Promise.resolve());

function setStatus(sid: string, status: SessionIndexItem["status"]) {
  const at = index.findIndex((i) => i.sessionId === sid);
  const modified = new Date().toISOString();
  index[at] = { ...index[at], status, modified };
  void emit("session_changed", index[at]);
  void emit("session_status", { sessionId: sid, status, modified });
}

/// Sent live and never logged, as the server does with these.
function flash(sid: string, payload: object) {
  const e = { id: `ev-${seq}`, sessionId: sid, harness: "claude_code", seq: seq++, ts: new Date().toISOString(), turnId: null, subagent: null, payload };
  void emit("agent_event", e as AgentEvent);
}

/// What the bot's child holds now, as the CLI reports each change.
const tasksChanged = () => flash(CHAT, { type: "background_tasks_changed", tasks: [...LIVE_TASKS] });

/// A run the bot starts now, logged as `make` logs it and sent live.
function startRun<T>(make: (at: (min: number) => string) => T): T {
  const log = logs.get(CHAT)!;
  const from = log.length;
  const run = make(() => new Date().toISOString());
  for (const e of log.slice(from)) void emit("agent_event", e);
  tasksChanged();
  return run;
}

/// A run that ends now, off the panel's running rows.
function endRun(run: Run | undefined) {
  const at = run ? LIVE_TASKS.findIndex((t) => t.taskId === run.taskId) : -1;
  if (!run || at < 0) return;
  LIVE_TASKS.splice(at, 1);
  const e = event(CHAT, { type: "subagent_completed", agentId: run.taskId, status: "completed", summary: null, usage: null }, new Date().toISOString());
  child(e, run.call, run.label);
  void emit("agent_event", e);
  tasksChanged();
}

/// Each open PR's `Monitor`, by task, which ends as the PR lands.
const watching = new Map<number, Run>();

const INVITES_PR = 215;
/// Story 2's webhooks PR: #214, as its proof screenshot shows it.
const WEBHOOKS_NUMBER = 214;
const PR_OF: Record<number, number> = { [INVITES]: INVITES_PR, [WEBHOOKS]: WEBHOOKS_NUMBER };

/// A PR mark changed on GitHub: the task's agent says so, and the app re-reads.
function prMoved(n: number, more: Partial<PrMark>) {
  const at = marks.findIndex((m) => m.headRefName === `worktree-task-${n}`);
  if (at < 0) marks.push(pr(n, PR_OF[n], more));
  else marks[at] = { ...marks[at], ...more };
  flash(id(n), { type: "repo_changed", pullRequest: true });
}

/// Open and waiting on a reviewer: "Needs review" on the task's row.
const IN_REVIEW: Partial<PrMark> = { reviewDecision: "REVIEW_REQUIRED", mergeStateStatus: "BLOCKED" };
const PASSED: Partial<PrMark> = { reviewDecision: "APPROVED", mergeStateStatus: "CLEAN" };
const MERGED: Partial<PrMark> = { state: "MERGED", mergeable: null, mergeStateStatus: null };

const INVITES_DONE = "Team invites are done and tested. Invites go out by email, and links last 7 days.";
const INVITES_PROOF = `${MEDIA}/bot-view.png`;
const WEBHOOKS_DONE =
  "Failed payments now retry on day 3 and day 7, and the customer gets an email to update their card. Tested end to end with Stripe test clocks.";
const WEBHOOKS_PROOF = `${MEDIA}/task-view.png`;

/// A task's last turn: it reports done with its screenshot, and the bot passes
/// both on, the screenshot drawn in its reply.
async function doneWithProof(n: number, reply: string, proof: string, alt: string) {
  setStatus(id(n), "completed");
  live(CHAT, report(n, `Done, and tested end to end. Screenshot: ${proof}`));
  await beat(400);
  await botTurn(say(`${reply}\n\n![${alt}](${proof})`));
  // Drawn before anything lands under it: a jump to a later step otherwise
  // adds rows first, and the picture growing after leaves the chat short of
  // the bottom.
  const file = proof.slice(MEDIA.length + 1);
  await until(() => [...chat().querySelectorAll("img")].find((img) => img.src.endsWith(file) && img.complete));
  await beat(1800);
}

/// The bot's merge once a PR passes review: it reads the news, merges, says so.
async function lands(n: number, said: string) {
  prMoved(n, PASSED);
  live(CHAT, report(n, "Review passed."));
  setStatus(CHAT, "in_progress");
  flash(CHAT, { type: "model_request_started" });
  await beat(1400);
  prMoved(n, MERGED);
  endRun(watching.get(n));
  await beat(600);
  live(CHAT, say(said));
  await beat(250);
  live(CHAT, done());
  setStatus(CHAT, "completed");
}

/// The bot hands the reader's go-ahead to the task, which opens its PR.
/// `meanwhile` plays while the task works.
async function approve(n: number, more: Partial<PrMark>, after: string, meanwhile = () => beat(2600)) {
  await botTurn(...sendTo(n, `Approved. Open the PR, and I'll merge it once ${after}.`));
  setStatus(id(n), "in_progress");
  await meanwhile();
  prMoved(n, more);
  setStatus(id(n), "completed");
  live(CHAT, report(n, `PR #${PR_OF[n]} is up.`));
  // The bot keeps an eye on it until it lands.
  const what = after === "checks pass" ? "CI" : "review";
  watching.set(n, startRun((at) => shell(0, "Monitor", `gh pr checks ${PR_OF[n]} --watch`, `Watch ${what} on PR #${PR_OF[n]}`, at)));
}

/// One turn of the bot's: the working dots, then each payload in turn.
async function botTurn(...payloads: object[]) {
  setStatus(CHAT, "in_progress");
  flash(CHAT, { type: "model_request_started" });
  await beat(1500);
  for (const p of payloads) {
    live(CHAT, p);
    await beat(250);
  }
  live(CHAT, done());
  setStatus(CHAT, "completed");
}

/// The bot's `dray session send` to a task, which the chat draws as a line.
function sendTo(n: number, text: string) {
  const call = `call-send-${seq}`;
  return [
    { type: "tool_call_started", callId: call, name: "Bash", toolType: "shell", input: { command: `dray session send ${id(n)} "${text}"` } },
    { type: "tool_call_completed", callId: call, result: { text: "Sent.\n", isError: false, structured: null, exitCode: 0, durationMs: 400, images: [] } },
  ];
}

/// A pointer the viewer can follow, since a click alone reads as magic: the
/// Mac's arrow, its tip at the point it names.
const pointer = document.createElement("div");
pointer.innerHTML =
  '<svg width="22" height="30" viewBox="0 0 22 30"><path d="M2.5 2.5v20.2l5.1-4.9 3.3 7.8 3.4-1.4-3.3-7.7h7.1z" fill="#000" stroke="#fff" stroke-width="1.5" stroke-linejoin="round"/></svg>';
/// One glide's travel in ms: quicker in the questions story, cut to fit its
/// 15–20s.
const GLIDE = QUESTIONS ? 560 : 800;
pointer.style.cssText =
  "position:fixed;z-index:9999;margin:-2.5px 0 0 -2.5px;pointer-events:none;transform-origin:2.5px 2.5px;opacity:0;" +
  "filter:drop-shadow(0 1px 2px rgba(0,0,0,.45));left:68%;top:104%;" +
  `transition:left ${GLIDE}ms cubic-bezier(.45,0,.2,1),top ${GLIDE}ms cubic-bezier(.45,0,.2,1),transform .12s,opacity .3s`;

/// Moves the pointer onto `el`, at `x` and `y` across it (0–1).
async function glide(el: Element, x = 0.5, y = 0.5) {
  if (!pace) return;
  if (!pointer.isConnected) document.body.append(pointer);
  pointer.style.opacity = "1";
  const r = el.getBoundingClientRect();
  pointer.style.left = `${r.left + r.width * x}px`;
  pointer.style.top = `${r.top + r.height * y}px`;
  await beat(GLIDE + 100);
}

async function press() {
  if (!pace) return;
  pointer.style.transform = "scale(.82)";
  await beat(130);
  pointer.style.transform = "";
  await beat(80);
}

/// Off to a quiet spot under the chat, out of the way of what comes next.
async function rest() {
  if (!pace) return;
  pointer.style.left = "52%";
  pointer.style.top = "78%";
  pointer.style.opacity = "0";
  await beat(300);
}

const chat = () => document.querySelector<HTMLElement>("[data-bot-chat]") ?? document;

/// The reader's 👍 on the bot's reply holding `text`, from its row's React button.
async function like(text: string) {
  const bubble = await until(() =>
    [...chat().querySelectorAll<HTMLElement>(".bot-bubble")].find((b) => b.textContent?.includes(text)),
  );
  const row = bubble.parentElement?.parentElement;
  const button = await until(() => row?.querySelector<HTMLElement>('[aria-label="React"]'));
  await glide(bubble, 0.8, 0.3);
  // What hovering the row shows.
  button.style.opacity = "1";
  await beat(500);
  await glide(button);
  await press();
  // Radix opens a menu on pointer down, not on click.
  button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0, pointerType: "mouse" }));
  const item = await until(() => document.querySelector<HTMLElement>('[role="menuitem"][aria-label="Like"]'));
  await beat(500);
  await glide(item);
  await press();
  item.click();
  await until(() => row?.querySelector('[aria-label="You reacted: Like"]'));
  button.style.opacity = "";
  await beat(500);
  await rest();
  await beat(1200);
}

/// Every step after the first, which is the page as it opens.
const firstSteps: (() => Promise<void>)[] = [
  // 2. Auto merge goes on, from the switch under the merge card.
  async () => {
    const on = await until(() => chat().querySelector<HTMLElement>('[role="switch"]'));
    // At its foot, so the switch stays in sight as it moves.
    await glide(on, 0.6, 0.85);
    await press();
    on.click();
    await until(() => on.getAttribute("aria-checked") === "true");
    await beat(1800);
  },

  // 3. The merge card goes, and the switch's strip with it.
  async () => {
    await rest();
    const card = await until(() => chat().querySelector<HTMLElement>(".merge-card"));
    const strip = card.nextElementSibling as HTMLElement | null;
    const gone = [card, ...(strip ? [strip] : [])];
    if (pace) {
      const gap = parseFloat(getComputedStyle(card.parentElement!).rowGap) || 0;
      const fade = gone.map((el) =>
        el.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(6px) scale(.98)" }], {
          duration: 380 * pace,
          easing: "ease-in",
          fill: "forwards",
        }),
      );
      await Promise.all(fade.map((a) => a.finished));
      const fold = gone.map((el) =>
        el.animate(
          [
            { height: `${el.offsetHeight}px`, marginTop: getComputedStyle(el).marginTop, marginBottom: "0px" },
            { height: "0px", marginTop: "0px", marginBottom: `${-gap}px` },
          ],
          { duration: 420 * pace, easing: "cubic-bezier(.4,0,.2,1)", fill: "forwards" },
        ),
      );
      await Promise.all(fold.map((a) => a.finished));
    }
    // A rule rather than the element's own style, so a remount stays hidden.
    document.documentElement.dataset.cardGone = "";
    await beat(1200);
  },

  // 4. The invites task says it's done, the bot passes it on with the task's
  //    screenshot, and the reader gives it a 👍.
  async () => {
    await doneWithProof(INVITES, INVITES_DONE, INVITES_PROOF, "The Developer bot with its tasks");
    await like(INVITES_DONE);
  },

  // 5. The bot hands the go-ahead on; the task opens the PR and its checks run.
  async () => {
    await approve(INVITES, { checksState: "RUNNING", mergeStateStatus: "BLOCKED" }, "checks pass");
    await beat(6000);
  },

  // 6. Checks pass, the bot merges it and says so.
  async () => {
    prMoved(INVITES, { checksState: "CLEAR", mergeStateStatus: "CLEAN" });
    live(CHAT, report(INVITES, "Checks are green."));
    setStatus(CHAT, "in_progress");
    flash(CHAT, { type: "model_request_started" });
    await beat(1600);
    prMoved(INVITES, { state: "MERGED", mergeable: null, mergeStateStatus: null });
    endRun(watching.get(INVITES));
    await beat(700);
    live(CHAT, say("Team invites are merged."));
    await beat(250);
    live(CHAT, done());
    setStatus(CHAT, "completed");
    await beat(1200);
    endRun(rebasing);
  },

  // 7. The reader says thanks, and the bot hearts it.
  () => thanks(),
];

const composer = () => until(() => document.querySelector<HTMLElement>('[contenteditable="true"]'));

/// Types `text` into the real composer a key at a time and sends it with the
/// pointer on Send; answers the message as the chat logged it.
async function typeAndSend(field: HTMLElement, text: string, key = 110, hold = 500) {
  field.focus();
  // A `key` of 0 pastes it whole.
  if (!key) document.execCommand("insertText", false, text);
  else
    for (const ch of text) {
      document.execCommand("insertText", false, ch);
      await beat(key);
    }
  await beat(hold);
  const send = await until(() => field.closest("form")?.querySelector<HTMLElement>('button[type="submit"]'));
  await glide(send);
  await press();
  send.click();
  return until(() =>
    [...logs.get(CHAT)!].reverse().find((e) => e.payload.type === "user_message" && e.payload.text.trim() === text),
  );
}

/// The reader thanks the bot, typed into the real composer and sent, and the
/// bot answers with a ❤️ on it in place of a reply.
async function thanks() {
  const field = await composer();
  await glide(field, 0.25, 0.5);
  await press();
  const sent = await typeAndSend(field, "Thanks!");
  await rest();
  setStatus(CHAT, "in_progress");
  flash(CHAT, { type: "model_request_started" });
  await beat(1500);
  live(CHAT, { type: "reaction", messageId: sent.id, emoji: "❤️", byUser: false });
  await beat(250);
  live(CHAT, done());
  setStatus(CHAT, "completed");
}

/// The subagent story 2 sends to read #215, which is done before it lands.
let checking: Run | undefined;

/// The second story's, Auto merge on from the start.
const secondSteps: (() => Promise<void>)[] = [
  // 2. The invites task is done; the bot passes it on with its screenshot.
  () => doneWithProof(INVITES, INVITES_DONE, INVITES_PROOF, "The Developer bot with its tasks"),

  // 3. The reader's 👍 approves it.
  () => like(INVITES_DONE),

  // 4. The task opens its PR, which goes into review, and the bot sends a
  //    subagent to read it against the ask.
  async () => {
    await approve(INVITES, IN_REVIEW, "review passes");
    await beat(900);
    checking = startRun((at) =>
      subagent(0, "Explore", "Read PR #215 against the invites ask", { status: "Reading app/settings/team/invite.ts", tool: "Read" }, at),
    );
    await beat(1500);
  },

  // 5. The webhooks task is done, with its own screenshot.
  () => doneWithProof(WEBHOOKS, WEBHOOKS_DONE, WEBHOOKS_PROOF, "The webhooks task with its PR"),

  // 6. And its 👍.
  () => like(WEBHOOKS_DONE),

  // 7. While the webhooks task opens its PR, the first one passes review and
  //    lands; then the webhooks PR is up, in review.
  async () => {
    await approve(WEBHOOKS, IN_REVIEW, "review passes", async () => {
      endRun(checking);
      await beat(600);
      await lands(INVITES, "Team invites are merged.");
      await beat(1400);
    });
    await beat(3200);
  },

  // 8. Soon after, the webhooks PR lands too, and the rebasing subagent is done.
  async () => {
    await lands(WEBHOOKS, "Payment retries are merged.");
    await beat(1200);
    endRun(rebasing);
  },

  // 9. The reader says thanks, and the bot hearts it.
  () => thanks(),
];

// ── the open questions story ─────────────────────────────────────────────────

const SHIP_ASK = "Ship the pricing page change today or after the launch?";
const DOCS_ASK = "Keep the old /docs links redirecting, or drop them?";
const SHIP_ANSWER = "Today, before the launch.";
/// The reader's aside, pasted in whole: what moves the chat past the questions.
const ASIDE =
  "Also, a customer says page two of their invoice PDF drops the footer, so the bank details and the payment link are cut off. It only happens on invoices with more than 12 line items.";
/// Asked in the story, pinned once the chat has moved past them.
const asked: OpenQuestion[] = [];

/// The Waiting on you card's row for `question`.
const questionRow = (question: string) =>
  [...chat().querySelectorAll<HTMLElement>('[role="button"][aria-expanded]')].find((r) => r.textContent?.includes(question));

/// A question the bot asks in a message of its own, kept for the card.
const ask = (question: string) => ({ ask: question });

/// One turn of the bot's, quicker than `botTurn`: the working dots, then each
/// part a beat apart — a message, a question, or a tool row's events.
async function quickTurn(...parts: (string | { ask: string } | object[])[]) {
  setStatus(CHAT, "in_progress");
  flash(CHAT, { type: "model_request_started" });
  await beat(600);
  for (const [i, part] of parts.entries()) {
    if (i) await beat(350);
    if (typeof part === "string") live(CHAT, say(part));
    else if (Array.isArray(part)) part.forEach((p) => live(CHAT, p));
    else {
      const e = live(CHAT, say(part.ask));
      asked.push({
        id: `q-${asked.length}`,
        sessionId: CHAT,
        text: part.ask,
        context: part.ask,
        eventId: e.id,
        requestId: null,
        source: "filed",
        askedAt: new Date().toISOString(),
      });
    }
  }
  await beat(150);
  live(CHAT, done());
  setStatus(CHAT, "completed");
}

/// A task reports done, and goes idle on the bot's Tasks panel.
async function reports(n: number, text: string) {
  setStatus(id(n), "completed");
  live(CHAT, report(n, text));
  await beat(200);
}

/// A task the bot starts mid-story, into the index and the Tasks panel.
function newTask(n: number) {
  const made = task(n, TITLES[n], { status: "in_progress" });
  index.push(made);
  void emit("session_changed", made);
  return startTask(n);
}

const questionSteps: (() => Promise<void>)[] = [
  // 2. The pricing task is done; the bot says so and asks when to ship.
  async () => {
    await reports(PRICING, "Done. Annual plans are on staging, and checkout charges the right plan.");
    await quickTurn(
      "Annual plans are on staging. The toggle works, and checkout charges the annual price with two months free.",
      ask(SHIP_ASK),
    );
  },

  // 3. The docs task is done; the bot says so and asks about the old links.
  async () => {
    await reports(DOCS, "Done. All 86 pages build at docs.pennant.app, and search works.");
    await quickTurn("The docs now live at docs.pennant.app. All 86 pages moved, and search works.", ask(DOCS_ASK));
  },

  // 4. The chat moves on: another task reports, the reader pastes in a
  //    customer's bug and the bot starts on it, a third task reports, and
  //    both questions scroll out of sight.
  async () => {
    await reports(AUDIT, "Done. Every invoice edit is logged with who made it, when, and the old and new values.");
    await quickTurn(
      "The audit log is on staging:\n\n- every invoice edit records who changed it, and when\n- the old value sits beside the new one\n- CSV exports carry the history too\n- edits made through the API are logged as well",
      sendTo(AUDIT, "Show the edit history on the invoice page too, under the totals."),
    );
    const field = await composer();
    await glide(field, 0.3, 0.5);
    await press();
    // Pasted, not typed.
    await typeAndSend(field, ASIDE, 0, 500);
    await rest();
    await quickTurn(
      newTask(PDF),
      "On it. Rows past the twelfth push the footer onto a page of its own, so the template needs to break before the totals. The task adds a test with 40 line items too.",
    );
    await beat(250);
    await reports(PORTAL, "Done. Dark mode follows the customer's system setting on every portal page.");
    await quickTurn(
      "Dark mode for the customer portal is on staging. Invoices, receipts and the payment page all follow the customer's system setting.",
      sendTo(PORTAL, "Open the PR once checks pass."),
      "That leaves the PDF footer as the one task still running. I'll bring it to you with a screenshot once it's tested.",
    );
    await beat(300);
  },

  // 5. Neither question was lost: both wait in Waiting on you.
  async () => {
    openQuestions.push(...asked);
    questionsChanged();
    await until(() => questionRow(DOCS_ASK) && questionRow(SHIP_ASK));
    await beat(900);
  },

  // 6. Reply on the pricing question's row: its quote drops into the composer.
  async () => {
    const row = await until(() => questionRow(SHIP_ASK));
    const reply = await until(() => row.querySelector<HTMLElement>('[aria-label="Reply"]'));
    const hover = reply.parentElement!;
    // Onto the row's far end, so the hover's buttons show by the pointer.
    await glide(row, 0.78, 0.5);
    // What hovering the row shows.
    row.style.background = "var(--fill-soft, color-mix(in oklab, var(--muted) 50%, transparent))";
    hover.style.opacity = "1";
    await beat(200);
    await glide(reply);
    await press();
    reply.click();
    await until(() => document.querySelector('[aria-label="Stop replying"]'));
    row.style.background = "";
    hover.style.opacity = "";
    // The strip grows the composer and moves the card, so the pointer leaves.
    await rest();
    await beat(400);
  },

  // 7. A short answer, typed and sent: the bubble carries the quote and the
  //    row clears, the docs question still pinned. The bot's 👍 on it
  //    closes its turn.
  async () => {
    const field = await composer();
    const sent = await typeAndSend(field, SHIP_ANSWER, 35, 300);
    await until(() => !questionRow(SHIP_ASK));
    await rest();
    setStatus(CHAT, "in_progress");
    flash(CHAT, { type: "model_request_started" });
    await beat(700);
    live(CHAT, { type: "reaction", messageId: sent.id, emoji: "👍", byUser: false });
    await beat(250);
    live(CHAT, done());
    setStatus(CHAT, "completed");
  },
];

const steps = QUESTIONS ? questionSteps : SECOND ? secondSteps : firstSteps;

if (STORY) {
  const gone = document.createElement("style");
  gone.textContent = "[data-card-gone] .merge-card, [data-card-gone] .merge-card + * { display: none !important; }";
  document.head.append(gone);

  let at = 0;
  document.documentElement.dataset.step = "1";
  /// How many steps are asked for: a press mid-step queues the next.
  let target = 0;
  let running = false;
  /// Plays steps until `to` of them have run, one beat apart.
  const run = async (to: number) => {
    target = Math.min(Math.max(target, to), steps.length);
    if (running) return;
    running = true;
    try {
      while (at < target) {
        await steps[at]();
        at++;
        // Where the story stands, for a script to read.
        document.documentElement.dataset.step = String(at + 1);
        // A jump still lets each step's layout settle: a reply's picture
        // growing under rows that land at once leaves the chat short of the
        // bottom.
        // The questions story is cut to about 15s, so its steps sit closer.
        if (at < target) await (pace ? beat(QUESTIONS ? 300 : 900) : sleep(400));
      }
    } catch (e) {
      console.info("[product-shot] story stopped:", String(e));
    } finally {
      running = false;
    }
  };

  // `&step=<n>` opens at step n of the story, the page as it opens being 1.
  const jump = Number(QUERY.get("step") ?? 1) - 1;
  if (jump > 0) {
    pace = 0;
    await run(jump);
    pace = PACE;
    // Rows that land faster than a reply's picture lays out can still leave
    // the chat short of the bottom, which a play never does.
    await sleep(800);
    document.querySelector<HTMLElement>('[aria-label="Scroll to bottom"]')?.click();
  }

  // Taken before the composer, which holds focus, unless it has text in it.
  addEventListener(
    "keydown",
    (e) => {
      const el = e.target as HTMLElement;
      const field = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
      // WebKit's empty editor can hold a zero-width character.
      const typed = (field ? el.value : el.isContentEditable ? (el.textContent ?? "") : "").replace(/[\s​-‍﻿]/g, "");
      if (typed || e.metaKey || e.ctrlKey || e.altKey) return;
      const key = e.key.toLowerCase();
      if (key === "arrowright") void run(Math.max(at, target) + 1);
      else if (key === " " || key === "p") void run(steps.length);
      else if (key === "arrowleft") {
        const back = new URL(location.href);
        back.searchParams.set("step", String(Math.max(at, 1)));
        back.searchParams.delete("play");
        location.replace(back);
      } else return;
      e.preventDefault();
      e.stopPropagation();
    },
    true,
  );

  if (QUERY.has("play")) {
    await beat(1500);
    void run(steps.length);
  }
}

export {};
