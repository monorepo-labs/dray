// Onboarding's bot pages (#2190), the real flow with Tauri's IPC mocked, beside
// Paper's R4 · 1–3, R3 · 4 and R4 · 5. `?step=face|colour|name|harness|task`
// opens on that page (face by default). `&agents=N` signs in the first N
// agents (3 by default): one skips the harness page. `&issues=0` gives the
// project no issues or pull requests, for R4 · 5b's suggestions. What the
// flow ends on is printed under the page. `&account=<name>` signs a Dray
// account in by that name, which the greeting takes over GitHub's.
// `&hue=<deg>` gives the bot a bare hue in no palette slot, as `dray bot new`
// can. `?step=import` opens on the import offer (#2294), whose scan finds
// sessions in three folders; `&imports=0` finds none, which skips the page.
// An import that brings one in ends the flow (`onStart` in the log) with no
// first-task page; Not now goes on to it.

import { mockIPC } from "@tauri-apps/api/mocks";
import React, { useState } from "react";
import ReactDOM from "react-dom/client";

import { BotFlow, type BotStep } from "@/components/onboarding/Onboarding";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { HARNESS_ORDER } from "@/lib/model";
import "../App.css";

const query = new URLSearchParams(location.search);
const step = (query.get("step") ?? "face") as BotStep;
const account = query.get("account");
const agents = Number(query.get("agents") ?? 3);
const quiet = query.get("issues") === "0";
const imports = query.get("imports") !== "0";
const IMPORTS = [
  { path: "/Users/demo/code/pennant", name: "pennant", attached: true, agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 6 }] },
  { path: "/Users/demo/code/ledger-api", name: "ledger-api", attached: false, agents: [{ harness: "claude_code", count: 12 }, { harness: "pi", count: 3 }] },
  { path: "/Users/demo/code/invoice-pdf", name: "invoice-pdf", attached: false, agents: [{ harness: "codex", count: 2 }] },
];
const day = (n: number) => new Date(Date.now() - n * 86_400_000).toISOString();

const model = (id: string, label: string, provider: string, secondary = false) => ({
  id, label, provider, secondary, efforts: [], defaultEffort: null, arg: id, acceptsImages: true, supportsFast: false,
});
const MODELS: Record<string, unknown[]> = {
  claude_code: [model("opus", "Opus 5.5", "anthropic"), model("sonnet", "Sonnet 5.5", "anthropic"), model("haiku", "Haiku 5.5", "anthropic")],
  codex: [model("gpt-6.2-sol", "GPT-6.2-Sol", "openai"), model("gpt-6.2-luna", "GPT-6.2-Luna", "openai"), model("gpt-6.2-terra", "GPT-6.2-Terra", "openai")],
  pi: [model("gpt-6.2-sol", "GPT-6.2-Sol", "openai-codex"), model("claude-opus-5-5", "Claude Opus 5.5", "anthropic"), model("kimi-k3", "Kimi K3", "openrouter")],
  opencode: [model("kimi-k3", "Kimi K3", "opencode"), model("glm-5.1", "GLM-5.1", "opencode"), model("qwen4-max", "Qwen4 Max", "opencode"), model("gpt-6.2-sol", "GPT-6.2-Sol", "openai")],
  grok: [model("grok-4.7", "Grok 4.7", "xai")],
  fx: [model("gpt-5.6-sol", "GPT-5.6-Sol", "gateway")],
  antigravity: [model("gemini-4-hydrogen", "Gemini 4 Hydrogen", "google")],
};

const hue = Number(query.get("hue") ?? NaN);
let bot = {
  id: "b1",
  name: "Dray Bot",
  path: "/Users/maya/.dray/bots/b1",
  created: day(0),
  avatar: Number.isFinite(hue) ? ({ shape: "round", hue } as { shape: string; hue: number; colour?: string }) : { shape: "round", hue: 250, colour: "white" },
  welcome: "x",
};
const pr = (number: number, title: string, checks: string, reviewDecision: string | null) => ({
  repo: "maya-k/pennant",
  ownerIsOrg: false,
  mark: {
    number, url: `https://github.com/maya-k/pennant/pull/${number}`, headRefName: "x", isDraft: false, state: "OPEN", checksState: checks,
    mergeable: null, mergeStateStatus: null, reviewDecision,
    listing: { title, author: "maya-k", authorAvatar: null, updatedAt: day(3), additions: 1, deletions: 1, commentCount: 0, isCrossRepository: false, viewerDidAuthor: true, reviewRequested: false },
  },
});
const issue = (n: number, title: string, age: number) => ({
  tracker: "github", id: String(n), identifier: `maya-k/pennant#${n}`, title, url: `https://github.com/maya-k/pennant/issues/${n}`, createdAt: day(age), updatedAt: day(age),
});

const ANSWERS: Record<string, (args: Record<string, unknown>) => unknown> = {
  agent_accounts: () =>
    HARNESS_ORDER.map((harness, i) => ({ harness, label: harness, installed: true, accounts: i < agents ? [{ state: "logged_in" }] : [], providers: [] })),
  recheck_gh: () => true,
  account_state: () => ({
    user: account ? { id: "u1", name: account, email: null, username: null, githubLogin: "maya-k", image: null } : null,
  }),
  get_integrations: () => ({ linear: null, github: { tracker: "github", userId: "maya-k", userName: "Maya Kowalski", orgName: "github.com" } }),
  list_bots: () => [bot],
  edit_bot: (a) => (bot = { ...bot, name: String(a.name), avatar: a.avatar as typeof bot.avatar }),
  list_models: (a) => MODELS[String(a.harness)] ?? [],
  list_projects: () => [{ path: "/Users/maya/pennant", name: "pennant", space: null, remote: "github.com/maya-k/pennant", lastSelected: day(0) }],
  github_repos: () => [
    { slug: "maya-k/pennant", description: null, path: "/Users/maya/pennant" },
    { slug: "maya-k/ledger-api", description: null, path: null },
    { slug: "maya-k/site", description: null, path: null },
  ],
  list_issues: () =>
    quiet ? [] : [issue(241, "Invoice PDF cuts off long line items", 2), issue(238, "Add Euro and Pound to the currency picker", 4), issue(236, "Dunning email shows the wrong due date", 6)],
  pr_search: () => ({
    viewer: "maya-k", orgs: [], failed: [],
    prs: quiet ? [] : [pr(244, "Stream the CSV export instead of building it in memory", "FAILING", null), pr(239, "Retry failed payments on a backoff schedule", "CLEAR", "REVIEW_REQUIRED")],
  }),
  import_scan: () => (imports ? IMPORTS : []),
  import_sessions: (args) => ({ imported: 1, projects: [], missing: [], picked: args.projects }),
  work_suggestions: () => [
    { title: "Finish the csv streaming work", detail: "csv-streaming", at: Date.now() / 1000 - 2 * 86_400, prompt: "Finish the work on the csv-streaming branch." },
    { title: "Test the latest change: Retry failed payments on a schedule", detail: "main", at: Date.now() / 1000 - 86_400, prompt: "Test the latest change on main." },
    { title: "Clear the 3 TODOs in invoice-pdf.tsx", detail: "invoice-pdf.tsx", at: null, prompt: "Clear the 3 TODOs in src/pdf/invoice-pdf.tsx." },
  ],
};

let log: (line: string) => void = () => {};
mockIPC(
  (cmd, args) => {
    const call = cmd === "server_invoke" ? (args as { cmd: string; args: Record<string, unknown> }) : { cmd, args: args as Record<string, unknown> };
    if (call.cmd === "greet_next") log(`greet_next: ${JSON.stringify(call.args.messages)}`);
    if (call.cmd === "add_project") log(`add_project: ${call.args.path}`);
    if (call.cmd === "import_sessions") log(`import_sessions: ${JSON.stringify(call.args.projects)}`);
    return ANSWERS[call.cmd]?.(call.args) ?? null;
  },
  { shouldMockEvents: true },
);

function Demo() {
  const [lines, setLines] = useState<string[]>([]);
  log = (line) => setLines((was) => [...was, line]);
  return (
    <>
      <BotFlow start={step} onStart={(ask) => log(`onStart: ${JSON.stringify(ask)}`)} />
      {lines.length > 0 && (
        <pre className="fixed right-4 bottom-4 left-4 z-[2000] rounded-lg bg-white/10 p-3 text-[12px] whitespace-pre-wrap text-white">
          {lines.join("\n")}
        </pre>
      )}
    </>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>
      <Demo />
      <DemoThemeBar />
    </TooltipProvider>
  </React.StrictMode>,
);
