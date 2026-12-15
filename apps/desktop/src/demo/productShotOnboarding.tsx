// `/demo/product-shot.html?view=onboarding`: the new onboarding as a scripted
// story for the product video, on the real onboarding pages over the real app,
// Tauri's IPC mocked and every value fake. Welcome; setup, where Claude Code is
// found and signed in and the GitHub CLI installs and signs in; the sign-in
// page; the bot's face, colour and name; its first task; and landing in its
// chat as it starts on that task. About 30s at the default pace.
//
// → takes one step, Space or P plays the rest, ← goes back one; `&play` plays
// on load, `&step=<n>` opens at step n, `&pace=` scales the pauses,
// `&lights=0` draws no traffic lights. Shot at a 1440 × 900 viewport.

import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import "streamdown/styles.css";

import type { GateView } from "@/components/SignInGate";
import type { AgentEvent, Bot, DrayUser, Model, SessionIndexItem } from "@/types/events";

const QUERY = new URLSearchParams(location.search);
const NOW = Date.now();
const ago = (min: number) => new Date(NOW - min * 60_000).toISOString();
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const REPO = "/Users/me/code/pennant";
const READER: DrayUser = {
  id: "u-demo",
  name: "Sam Carter",
  email: null,
  username: "sam",
  githubLogin: "sam-codes",
  image: null,
  providers: ["github"],
};
const BOT_NAME = "Atlas";
let bot: Bot = {
  id: "b0000201",
  name: "Dray Bot",
  path: "/Users/me/.dray/bots/b0000201",
  created: ago(2),
  avatar: { shape: "round", hue: 250, colour: "white" },
  welcome: "Hi, I'm Dray Bot.",
};

/// The suggestion picked on the first-task page, and the task the bot starts on it.
const IDEA = "Finish the CSV streaming work";
const TASK_TITLE = "Finish the CSV streaming work";

// What the machine has, moved by the story: Claude Code installed but signed
// out, the GitHub CLI missing, nobody signed in to Dray.
let claudeIn = false;
let ghInstalled = false;
let ghIn = false;
let account: DrayUser | null = null;
let ghInstall: (found: boolean) => void = () => {};

// ── the app's world ───────────────────────────────────────────────────────────

const index: SessionIndexItem[] = [];
const logs = new Map<string, AgentEvent[]>();
let seq = 0;
/// The bot chat's session, minted by the app on its first send.
let chat = "";

function item(sessionId: string, title: string, more: Partial<SessionIndexItem>): SessionIndexItem {
  return {
    sessionId,
    harness: "claude_code",
    cwd: bot.path,
    projectPath: bot.path,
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
    created: new Date().toISOString(),
    modified: new Date().toISOString(),
    archived: false,
    pinned: false,
    hidden: false,
    aside: false,
    continueOff: false,
    ...more,
  } as SessionIndexItem;
}

function event(sessionId: string, payload: object): AgentEvent {
  const e = {
    id: `ev-${seq}`,
    sessionId,
    harness: "claude_code",
    seq: seq++,
    ts: new Date().toISOString(),
    turnId: null,
    subagent: null,
    payload,
  } as AgentEvent;
  (logs.get(sessionId) ?? logs.set(sessionId, []).get(sessionId)!).push(e);
  return e;
}

/// Appends to a log and sends it live, as the server does.
const live = (sid: string, payload: object) => void emit("agent_event", event(sid, payload));
/// Sent live and never logged, as the server does with these.
const flash = (sid: string, payload: object) =>
  void emit("agent_event", { id: `ev-${seq}`, sessionId: sid, harness: "claude_code", seq: seq++, ts: new Date().toISOString(), turnId: null, subagent: null, payload });

const user = (text: string) => ({ type: "user_message", text, images: [], issues: [], baseline: null, queued: false, from: null, cwd: null });
const say = (text: string) => ({ type: "assistant_text", block: null, text });
const done = () => ({
  type: "turn_completed",
  status: "success",
  stopReason: "end_turn",
  finalText: null,
  usage: null,
  durationMs: 6000,
  head: null,
  authFailed: false,
});

function setStatus(sid: string, status: SessionIndexItem["status"]) {
  const at = index.findIndex((i) => i.sessionId === sid);
  if (at < 0) return;
  const modified = new Date().toISOString();
  index[at] = { ...index[at], status, modified };
  void emit("session_changed", index[at]);
  void emit("session_status", { sessionId: sid, status, modified });
}

const model = (id: string, label: string): Model => ({
  id,
  label,
  efforts: ["low", "medium", "high", "xhigh", "max"],
  defaultEffort: "high",
  arg: id,
  provider: "anthropic",
  acceptsImages: true,
  secondary: false,
  supportsFast: true,
});
const MODELS = [model("opus", "Opus 5.5"), model("sonnet", "Sonnet 5.5"), model("haiku", "Haiku 5.5")];

const HARNESSES = ["claude_code", "codex", "pi", "fx", "grok", "opencode", "antigravity"] as const;
const LABELS: Record<string, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  pi: "pi",
  fx: "fx",
  grok: "Grok",
  opencode: "OpenCode",
  antigravity: "Antigravity",
};
const LOGIN = { id: "oauth", label: "Claude account", needsKey: false, command: "claude login" };

async function answer(cmd: string, a: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
    // Onboarding's own reads and writes.
    case "agent_accounts":
      return HARNESSES.map((harness) => ({
        harness,
        label: LABELS[harness],
        installed: harness === "claude_code",
        accounts:
          harness === "claude_code"
            ? [{ provider: null, label: "Claude", state: claudeIn ? "logged_in" : "logged_out", detail: null }]
            : [],
        providers: [],
      }));
    case "agent_sign_in_choices":
      return { options: [LOGIN], providers: [] };
    case "agent_auth_options":
      return [LOGIN];
    case "agent_availability":
      return [{ harness: "claude_code", label: "Claude Code", available: true, reason: "", installCommand: null, docsUrl: null, loginCommand: "", loginHint: null }];
    case "recheck_gh":
      return ghInstalled;
    case "install_gh":
      return new Promise((resolve) => (ghInstall = resolve));
    case "get_integrations":
      return {
        linear: null,
        github: ghIn ? { tracker: "github", userId: "sam-codes", userName: "Sam Carter", orgName: "github.com" } : null,
      };
    case "account_state":
      return { user: account, signingIn: null, finishing: false, error: null, emailOff: false };
    case "list_bots":
      return [bot];
    case "edit_bot":
      bot = { ...bot, name: String(a.name), avatar: a.avatar as Bot["avatar"] };
      void emit("bots_changed", {});
      return bot;
    case "greet_next":
      bot = { ...bot, greeting: a.messages as string[] };
      void emit("bots_changed", {});
      return null;
    case "list_projects":
      return [{ path: REPO, name: "pennant", space: null, remote: "github.com/acme/pennant", lastSelected: ago(30) }];
    case "github_repos":
      return [{ slug: "acme/pennant", description: null, path: REPO }];
    // No issues or pull requests, so the page offers what it read off the
    // checkout, in plain words.
    case "list_issues":
      return [];
    case "pr_search":
      return { viewer: "sam-codes", orgs: [], failed: [], prs: [] };
    case "work_suggestions":
      return [
        { title: IDEA, detail: "csv-streaming", at: NOW / 1000 - 2 * 86_400, prompt: "Finish the work on the csv-streaming branch." },
        { title: "Test the latest change to payment retries", detail: "main", at: NOW / 1000 - 86_400, prompt: "Test the latest change on main." },
        { title: "Clear the three TODOs in the invoice PDF", detail: "invoice-pdf.tsx", at: null, prompt: "Clear the TODOs in src/pdf/invoice-pdf.tsx." },
      ];

    // The app's.
    case "list_servers":
      return [];
    case "list_session_index_items":
      return index.filter((i) => !!a.archived === i.archived);
    case "session_index_item":
      return index.find((i) => i.sessionId === a.sessionId) ?? null;
    case "get_session_by_id": {
      const found = index.find((i) => i.sessionId === a.sessionId);
      return found ? { ...found, events: logs.get(found.sessionId) ?? [], olderBefore: null } : null;
    }
    case "get_session_page":
      return { events: [], olderBefore: null };
    case "get_session_since":
      return [];
    case "bot_previews":
      return {};
    case "list_models":
      return MODELS;
    case "list_branches":
      return { current: "main", branches: ["main"], defaultBase: "main", dirty: 0 };
    case "worktree_disposition":
      return { exists: false, changedFiles: 0, unpushedCommits: 0 };
    case "send_msg": {
      const sid = String(a.sessionId);
      if (a.isNewSession) {
        // The server writes the bot's welcome to a new chat's log ahead of the prompt.
        chat = sid;
        const made = item(sid, bot.name, { status: "in_progress" });
        index.push(made);
        for (const line of bot.greeting ?? []) event(sid, say(line));
        event(sid, user(String(a.prompt)));
        return { snapshot: { ...made, events: logs.get(sid) ?? [], olderBefore: null, lite: false }, queued: null, issues: [] };
      }
      setTimeout(() => live(sid, user(String(a.prompt))), 60);
      return { snapshot: null, queued: null, issues: [] };
    }
    case "list_subagents":
      return { runs: [], next: null };
    case "server_caches":
      return {};
    case "pr_marks":
    case "browser_tabs":
    case "list_open_apps":
    case "list_drafts":
    case "list_slash_commands":
    case "check_agent_updates":
    case "list_local_servers":
    case "open_questions":
    case "browser_pins":
      return [];
    case "network_offline":
      return false;
    case "terminal_events":
      return null;
    case "check_update":
    case "auto_merge_card":
    case "local_server":
    case "run_agent_login":
    case "run_gh_login":
    case "add_project":
      return null;
    default:
      // Writes the app makes in passing — selection, read marks, analytics.
      if (/^(set_|mark_|track_|notify_|warm_|reconnect_|watch_|island_|configure_|save_|recheck_)/.test(cmd)) return null;
      console.info("[product-shot] nothing stubbed for", cmd, a);
      throw `demo: nothing stubbed for ${cmd}`;
  }
}

// Shortcut hints and the gh sign-in as a Mac has them, whatever browser takes
// the shot. Before the app's modules load, which read it once.
Object.defineProperty(navigator, "platform", { get: () => "MacIntel" });
mockIPC(
  async (cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    return cmd === "server_invoke" ? answer(String(a.cmd), (a.args ?? {}) as Record<string, unknown>) : answer(cmd, a);
  },
  { shouldMockEvents: true },
);
// A browser that never ran Dray would otherwise open on "What's new".
const realFetch = window.fetch;
window.fetch = (input, init) =>
  String(input instanceof Request ? input.url : input).endsWith("/changelog.json")
    ? Promise.resolve(new Response("[]", { headers: { "content-type": "application/json" } }))
    : realFetch(input, init);
// A browser's full screen reads to the app as the Mac's, which has no traffic
// lights and drops their slot, so the lights drawn below would sit on the
// sidebar. The page is a windowed Mac's whatever the browser does.
const matchMedia = window.matchMedia.bind(window);
window.matchMedia = (query: string) => matchMedia(/display-mode:\s*fullscreen/.test(query) ? "not all" : query);
// The bot's pages show once setup ends, here as in the app: an earlier play's
// flag would put them up at once.
localStorage.removeItem("dray.onboardingBot");

// After the mock: the app's modules reach for Tauri as they load.
const { setMode, setTheme } = await import("@/hooks/useTheme");
const { default: App } = await import("@/App");
const { BotOnboarding, Page, Setup } = await import("@/components/onboarding/Onboarding");
const { default: Welcome, MUSIC_UP_AT } = await import("@/components/onboarding/Welcome");
const { useAgentSetup, useGithubSetup } = await import("@/components/onboarding/agents");
const { finishSetup } = await import("@/components/onboarding/state");
const { startOnboardingMusic } = await import("@/components/onboarding/welcomeSounds");
const { default: SignInGate } = await import("@/components/SignInGate");
setTheme("default");
setMode("dark");

// ── the pages before the app ─────────────────────────────────────────────────

type Phase = "welcome" | "setup" | "gate" | "app";
const CHOOSE: GateView = {
  kind: "choose",
  revoked: false,
  error: null,
  offline: false,
  emailOff: false,
  lastUsed: null,
  required: false,
  canSkip: false,
};
let toPhase: (phase: Phase) => void = () => {};
let toGate: (view: GateView) => void = () => {};
/// Settles once `Front` has mounted and the setters above are its own: a
/// step run before that moves nothing.
let mounted: () => void = () => {};
const frontUp = new Promise<void>((resolve) => (mounted = resolve));

/// Welcome, setup and the sign-in page, as the app strings them, held on each
/// until the story moves on rather than moving on by their own timers.
function Front() {
  const [phase, setPhase] = useState<Phase>("welcome");
  const [gate, setGate] = useState<GateView>(CHOOSE);
  toPhase = setPhase;
  toGate = setGate;
  const agents = useAgentSetup();
  const github = useGithubSetup();
  useEffect(() => startOnboardingMusic(MUSIC_UP_AT), []);
  useEffect(() => mounted(), []);
  if (phase === "welcome")
    return (
      <Page tiles={false} mute={false}>
        <Welcome onNext={() => {}} />
      </Page>
    );
  if (phase === "setup")
    return (
      <Page tiles={false}>
        <Setup agents={agents} github={github} onNext={() => {}} />
      </Page>
    );
  if (phase === "gate")
    return (
      <SignInGate
        view={gate}
        onPick={(method) => setGate({ kind: "waiting", method, finishing: false })}
        onOpenAgain={() => {}}
        onCancel={() => {}}
        onSkip={() => {}}
      />
    );
  return null;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
    <BotOnboarding />
    <Front />
  </React.StrictMode>,
);
const opened = Date.now();

// The dev strip (branch label, face switches) has no place in a product shot.
const hideDev = document.createElement("style");
hideDev.textContent = "[data-dev-badge]{visibility:hidden}";
document.head.append(hideDev);
// macOS draws the traffic lights natively, so a page leaves their slot empty.
if (QUERY.get("lights") !== "0") {
  const lights = document.createElement("div");
  lights.style.cssText = "position:fixed;z-index:9999;left:13px;top:12px;display:flex;gap:8px;pointer-events:none";
  for (const [fill, rim] of [["#ff5f57", "#e2463f"], ["#febc2e", "#e1a116"], ["#28c840", "#14ae2b"]]) {
    const dot = document.createElement("span");
    dot.style.cssText = `width:12px;height:12px;border-radius:50%;background:${fill};box-shadow:inset 0 0 0 .5px ${rim}`;
    lights.append(dot);
  }
  document.body.append(lights);
}

// ── the story ─────────────────────────────────────────────────────────────────

const PACE = Number(QUERY.get("pace") ?? 1);
/// 0 while jumping to a step, which plays it at once and draws no pointer.
let pace = PACE;
const beat = (ms: number) => (pace ? sleep(ms * pace) : Promise.resolve());

async function until<T>(get: () => T | null | undefined | false, ms = 20_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const found = get();
    if (found) return found;
    if (Date.now() > end) throw new Error("demo: timed out waiting");
    await sleep(50);
  }
}

const byText = (text: string) =>
  [...document.querySelectorAll<HTMLElement>("*")].find((el) => el.children.length === 0 && el.textContent?.trim() === text);
/// The button drawn around the words `text`.
const buttonOf = (text: string) => byText(text)?.closest<HTMLElement>("button");

/// The window coming back from a terminal or a browser, which is when setup
/// reads the machine again.
function refocus() {
  window.dispatchEvent(new Event("blur"));
  window.dispatchEvent(new Event("focus"));
}

/// A pointer the viewer can follow: the Mac's arrow, its tip at the point it names.
const pointer = document.createElement("div");
pointer.innerHTML =
  '<svg width="22" height="30" viewBox="0 0 22 30"><path d="M2.5 2.5v20.2l5.1-4.9 3.3 7.8 3.4-1.4-3.3-7.7h7.1z" fill="#000" stroke="#fff" stroke-width="1.5" stroke-linejoin="round"/></svg>';
const GLIDE = 560;
pointer.style.cssText =
  "position:fixed;z-index:9999;margin:-2.5px 0 0 -2.5px;pointer-events:none;transform-origin:2.5px 2.5px;opacity:0;" +
  "filter:drop-shadow(0 1px 2px rgba(0,0,0,.45));left:50%;top:104%;" +
  `transition:left ${GLIDE}ms cubic-bezier(.45,0,.2,1),top ${GLIDE}ms cubic-bezier(.45,0,.2,1),transform .12s,opacity .3s`;

/// Moves the pointer onto `el`, at `x` and `y` across it (0–1).
async function glide(el: Element, x = 0.5, y = 0.5) {
  if (!pace) return;
  if (!pointer.isConnected) document.body.append(pointer);
  pointer.style.opacity = "1";
  const r = el.getBoundingClientRect();
  pointer.style.left = `${r.left + r.width * x}px`;
  pointer.style.top = `${r.top + r.height * y}px`;
  await beat(GLIDE + 80);
}

async function press() {
  if (!pace) return;
  pointer.style.transform = "scale(.82)";
  await beat(120);
  pointer.style.transform = "";
  await beat(60);
}

/// Glides onto `el`, presses and clicks it.
async function clickOn(el: HTMLElement, x = 0.5, y = 0.5) {
  await glide(el, x, y);
  await press();
  el.click();
}

function hidePointer() {
  pointer.style.opacity = "0";
}

/// The carousel's face one place right of the middle. Read off where each face
/// is going, its inline `translate`, not where it is drawn: mid-slide, as in a
/// jump, the face leaving the middle is still the biggest.
function nextFace() {
  const right = [...document.querySelectorAll<HTMLElement>("main button[aria-label]")]
    .map((b) => ({ b, x: parseFloat(b.style.translate) }))
    .filter(({ x }) => x > 0)
    .sort((a, b) => a.x - b.x);
  return right[0]?.b;
}

/// Types `text` into a React input a key at a time.
async function typeInto(input: HTMLInputElement, text: string, key = 110) {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  for (let i = 1; i <= text.length; i++) {
    set.call(input, text.slice(0, i));
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await beat(key);
  }
}

/// The page's own key for "this one", as the reader would press it.
const enter = () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));

const steps: (() => Promise<void>)[] = [
  // 2. Setup: Dray looks the machine over, card after card.
  async () => {
    // The welcome plays out first: the wordmark's light, then its words.
    await beat(Math.max(0, 6200 - (Date.now() - opened)));
    toPhase("setup");
    // Claude Code's card answers first; the rest go on answering under the
    // next step.
    await until(() => buttonOf("Claude Code"));
    await beat(200);
  },

  // 3. Claude Code was found signed out: it signs in, and lands.
  async () => {
    const card = await until(() => buttonOf("Claude Code"));
    await clickOn(card, 0.5, 0.45);
    await until(() => byText("Finish signing in"));
    await beat(900);
    claudeIn = true;
    refocus();
    await until(() => !byText("Finish signing in"));
    await beat(300);
  },

  // 4. The GitHub CLI installs, signs in, and setup is done.
  async () => {
    const card = await until(() => buttonOf("GitHub CLI"));
    await clickOn(card, 0.85, 0.5);
    await until(() => byText("Installing…"));
    await beat(1100);
    ghInstalled = true;
    ghInstall(true);
    await until(() => byText("Finish signing in"));
    await beat(800);
    ghIn = true;
    refocus();
    await until(() => !byText("Finish signing in") && !byText("Sign in") && !byText("Checking…"));
    hidePointer();
    await beat(700);
  },

  // 5. Sign in to Dray with GitHub, finished in the browser.
  async () => {
    toPhase("gate");
    const github = await until(() => byText("GitHub")?.closest<HTMLElement>("button, [role=button]"));
    await beat(400);
    await clickOn(github);
    await until(() => byText("Waiting for your browser"));
    await beat(800);
    toGate({ kind: "waiting", method: "github", finishing: true });
    hidePointer();
    await beat(400);
  },

  // 6. Signed in: on to the bot's pages.
  async () => {
    account = READER;
    void emit("account_changed", {});
    toPhase("app");
    finishSetup();
    await until(() => byText("Pick a face for your bot."));
    await beat(500);
  },

  // 7. A face: two along the carousel, then this one.
  async () => {
    for (let i = 0; i < 2; i++) {
      await clickOn(await until(nextFace));
      await beat(300);
    }
    hidePointer();
    await beat(200);
    enter();
    await until(() => byText("Now its colour."));
    await beat(300);
  },

  // 8. Its colour, each pick fading in over the last.
  async () => {
    for (const label of ["Green", "Blue"]) {
      const dot = await until(() => document.querySelector<HTMLElement>(`button[aria-label="${label}"]`));
      await clickOn(dot);
      await beat(450);
    }
    hidePointer();
    enter();
    await until(() => byText("Now give it a name."));
    await beat(300);
  },

  // 9. Its name, typed, then Enter.
  async () => {
    const input = await until(() => document.querySelector<HTMLInputElement>('input[aria-label="Bot name"]'));
    await typeInto(input, BOT_NAME);
    await beat(400);
    enter();
    await until(() => byText(IDEA));
    await beat(500);
  },

  // 10. Its first task, from what the project had going; the bot's chat opens on it.
  async () => {
    const idea = await until(() => buttonOf(IDEA));
    await clickOn(idea, 0.3, 0.5);
    hidePointer();
    await until(() => chat && document.querySelector("[data-bot-chat]"));
    await beat(900);
  },

  // 11. The bot starts on it, and says so.
  async () => {
    setStatus(chat, "in_progress");
    flash(chat, { type: "model_request_started" });
    await beat(1300);
    const task = item("019a7d00-0000-7000-8000-000000000301", TASK_TITLE, {
      cwd: `${REPO}/.claude/worktrees/csv-streaming`,
      projectPath: REPO,
      worktreeName: "csv-streaming",
      branch: "worktree-csv-streaming",
      parentSessionId: chat,
      hidden: true,
      status: "in_progress",
    });
    index.push(task);
    void emit("session_changed", task);
    live(chat, {
      type: "tool_call_started",
      callId: "call-new",
      name: "Bash",
      toolType: "shell",
      input: { command: `dray session new --project ${REPO} --title "${TASK_TITLE}" "Finish the work on the csv-streaming branch."` },
    });
    live(chat, {
      type: "tool_call_completed",
      callId: "call-new",
      result: { text: `${task.sessionId}\n`, isError: false, structured: null, exitCode: 0, durationMs: 800, images: [] },
    });
    await beat(500);
    live(chat, say(`On it, Sam. A task is finishing the CSV streaming work in pennant now, and I'll tell you when it's ready for a look.`));
    await beat(250);
    live(chat, done());
    setStatus(chat, "completed");
  },
];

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
      if (at < target) await beat(250);
    }
  } catch (e) {
    console.info("[product-shot] story stopped:", String(e));
  } finally {
    running = false;
  }
};

/// Set while `&step=` plays the story up to its step, when a key waits.
let jumping = false;

// Registered before any page mounts, so it runs ahead of the pages' own keys,
// which would take ← and → as a face or a colour: the story's keys are the
// reader's, the pages' are the script's.
addEventListener(
  "keydown",
  (e) => {
    if (!e.isTrusted) return;
    const el = e.target as HTMLElement;
    const typed = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement ? el.value : el.isContentEditable ? (el.textContent ?? "") : "";
    if (typed.replace(/[\s​-‍﻿]/g, "") || e.metaKey || e.ctrlKey || e.altKey) return;
    const key = e.key.toLowerCase();
    if (jumping && ["arrowright", "arrowleft", " ", "p"].includes(key)) {
      e.preventDefault();
      e.stopImmediatePropagation();
      return;
    }
    if (key === "arrowright") void run(Math.max(at, target) + 1);
    else if (key === " " || key === "p") void run(steps.length);
    else if (key === "arrowleft") {
      const back = new URL(location.href);
      back.searchParams.set("step", String(Math.max(at, 1)));
      back.searchParams.delete("play");
      location.replace(back);
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  },
  true,
);

// `&step=<n>` opens at step n of the story, the page as it opens being 1.
const jump = Number(QUERY.get("step") ?? 1) - 1;
await frontUp;
if (jump > 0) {
  pace = 0;
  jumping = true;
  await run(jump);
  jumping = false;
  pace = PACE;
}

if (QUERY.has("play")) {
  await beat(300);
  void run(steps.length);
}

export {};
