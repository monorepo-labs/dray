// The whole app for public product screenshots of Pennant, a made-up
// invoicing SaaS: a Developer bot's chat open with its Tasks tab beside it —
// PRs ready to merge, one on checks, one merged, two working, one idle and one
// waiting on the reader — under Marketer and CEO bots of its own. Tauri's IPC
// is mocked and holds it all in the page, so it needs no server and draws the
// same every time. The approach and fakes are bots-video's.
//
//   /demo/product-shot.html            the Developer bot's page
//   /demo/product-shot.html?view=task  one of its tasks mid-turn, its PR in the panel
//   &lights=0                          no drawn traffic lights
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
  PullRequest,
  SessionIndexItem,
} from "@/types/events";

const NOW = Date.now();
/// The webhooks task's own page, mid-turn; the bot's page otherwise.
const TASK_VIEW = new URLSearchParams(location.search).get("view") === "task";
const ago = (min: number) => new Date(NOW - min * 60_000).toISOString();

const REPO = "/Users/me/code/pennant";
const GITHUB = "https://github.com/acme/pennant";
const BOT: Bot = {
  id: "b0000101",
  name: "Developer",
  path: "/Users/me/.dray/bots/b0000101",
  created: ago(3 * 24 * 60),
  avatar: { shape: "boxy", hue: 160 },
};

const MARKETER: Bot = {
  id: "b0000102",
  name: "Marketer",
  path: "/Users/me/.dray/bots/b0000102",
  created: ago(3 * 24 * 60 - 5),
  avatar: { shape: "sun", hue: 30 },
};
const CEO: Bot = {
  id: "b0000103",
  name: "CEO",
  path: "/Users/me/.dray/bots/b0000103",
  created: ago(3 * 24 * 60 - 9),
  avatar: { shape: "hexagon", hue: 280 },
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

const TITLES: Record<number, string> = {
  [WEBHOOKS]: "Retry failed payments via Stripe webhooks",
  [CSV]: "Export invoices as CSV",
  [INVITES]: "Team invites by email",
  [CHART]: "Dashboard: monthly revenue chart",
  [DUE_DATES]: "Fix due dates across time zones",
  [PRICING]: "Pricing page: annual plans",
  [AUDIT]: "Audit log for invoice edits",
  [PORTAL]: "Dark mode for the customer portal",
};

const PRICING_ASK = "Should the pricing toggle default to annual or monthly billing?";

const botChat = (bot: Bot, sessionId: string, more: Partial<SessionIndexItem>) =>
  item(sessionId, bot.name, { cwd: bot.path, projectPath: bot.path, created: bot.created, ...more });

const index: SessionIndexItem[] = [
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

const marks: PrMark[] = [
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

function history() {
  const log = (payload: object, min: number) => event(CHAT, payload, ago(min));

  log(
    user(
      "Today's list: retry failed card payments off Stripe's webhooks, CSV export on the invoices page, team invites by email, and a monthly revenue chart on the dashboard.",
    ),
    240,
  );
  for (const n of [WEBHOOKS, CSV, INVITES, CHART]) for (const p of startTask(n)) log(p, 240);
  log(say("Four tasks running. I'll bring each PR to you once its checks pass."), 240);
  log(done(), 240);

  log(user("A customer says due dates show a day early for anyone west of UTC. Can that go first?"), 205);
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
  for (const n of [PRICING, AUDIT, PORTAL]) for (const p of startTask(n)) log(p, 140);
  log(done(), 140);

  log(report(CSV, "PR #212 is up."), 55);
  log(mergeCard(CSV, 212), 55);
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
  log(done(), 12);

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
  },
];

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const find = (sid: string) => index.find((i) => i.sessionId === sid);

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

// Shortcut hints as a Mac draws them (⌘, not Ctrl), whatever browser takes
// the shot. Before the app's modules load, which read it once.
Object.defineProperty(navigator, "platform", { get: () => "MacIntel" });
mockConvertFileSrc("macos");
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
void emit("live_state", { asks: [ASK], tasks: [], secrets: [] });
row.click();
// The dev build's branch label has no place in a product shot.
const badge = [...document.querySelectorAll<HTMLElement>("aside div")].find((el) => /^Dev( · |$)/.test(el.textContent ?? ""));
if (badge) badge.style.visibility = "hidden";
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
(await until(() => document.querySelector<HTMLElement>('[data-bot-chat] [aria-label="Dismiss"]'), 3000).catch(() => null))?.click();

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

export {};
