import type { BuiltinHarness } from "@/lib/acpAgents";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useSyncExternalStore } from "react";

import { wakeIfAsleep } from "@/lib/boat";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { invokeNewer } from "@/lib/serverUpdate";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import { agentLabel } from "@/lib/model";
import type { AgentAccounts, Bot, BotExport, BotLeft, Harness, IntegrationsView } from "@/types/events";

/// Cloud for bots (#1862): one Dray-hosted machine all the reader's cloud bots
/// share, on a $12 monthly plan bought from the app. Read from the site's
/// `/api/app/cloud/bots` through the local server's sign-in (`cloud_api`).

export type CloudBots = {
  /// Dodo is set up on the site: without it nothing can be bought.
  payments: boolean;
  priceCents: number;
  includedHours: number;
  centsPerHour: number;
  /// What Buy hours offers, in dollars.
  creditDollars: number[];
  /// The org billed: the oldest one the reader owns.
  org: { id: string; name: string; slug: string } | null;
  plan: { name: string; status: string; periodEnd: string; ends: boolean } | null;
  hours: { used: number; included: number; extra: number } | null;
  machine: { id: string } | null;
};

const call = <T>(method: string, path: string, body?: unknown) =>
  invoke<T>("cloud_api", { method, path, body: body ?? null }, LOCAL);

type State = { bots: CloudBots | null; error: string | null };
let state: State = { bots: null, error: null };
const changed = channel<void>();

export function refreshCloudBots(): Promise<CloudBots | null> {
  return call<CloudBots>("GET", "bots").then(
    (bots) => {
      state = { bots, error: null };
      changed.emit();
      return bots;
    },
    (e) => {
      state = { ...state, error: String(e) };
      changed.emit();
      return null;
    },
  );
}

/// The reader's Cloud for bots, read when first wanted and again on `refresh`.
export function useCloudBots(wanted = true): State {
  useEffect(() => {
    if (wanted) void refreshCloudBots();
  }, [wanted]);
  return useSyncExternalStore(changed.subscribe, () => state);
}

/// Opens Dodo's checkout for the plan in the browser, then reads the account
/// until the plan shows, for up to 15 minutes. Answers whether it did.
export async function subscribe(signal?: AbortSignal): Promise<boolean> {
  const { url } = await call<{ url: string | null }>("POST", "bots/checkout");
  if (url) await openUrl(url);
  const deadline = Date.now() + 15 * 60_000;
  while (Date.now() < deadline && !signal?.aborted) {
    const bots = await refreshCloudBots();
    if (bots?.plan) return true;
    await new Promise((r) => setTimeout(r, 3000));
  }
  return false;
}

/// More hours: a checkout for `dollars` of credit, spent once the plan's are used.
export async function buyHours(dollars: number) {
  const { url } = await call<{ url: string }>("POST", "bots/credits", { dollars });
  await openUrl(url);
}

/// Dodo's portal: cancel the plan, change the card.
export async function manageBots() {
  const { url } = await call<{ url: string | null }>("POST", "bots/manage");
  if (url) await openUrl(url);
}

/// The machine the reader's cloud bots share, made the first time and woken
/// after: its server id once connected.
export const startBotMachine = () =>
  invoke<ServerId>("start_cloud_machine", { repo: null, org: null, size: null, kind: "bot", task: null }, LOCAL);

/// The sign-ins a cloud machine offers, each the agent's own login: Claude
/// Code, Codex and GitHub always listed, the other agents added (Add agent).
export type SignInAgent = "claude" | "codex" | "gh" | "grok" | "fx" | "pi" | "omp" | "opencode" | "antigravity";

export const SIGN_IN_AGENTS: { agent: SignInAgent; label: string }[] = [
  { agent: "claude", label: "Claude Code" },
  { agent: "codex", label: "Codex" },
  { agent: "gh", label: "GitHub" },
];

/// The agent a sign-in is for, gh being none.
export const harnessOfSignIn = (agent: SignInAgent): Harness | null =>
  agent === "gh" ? null : agent === "claude" ? "claude_code" : agent;

/// The sign-in an agent is signed in through.
export const signInOf = (harness: BuiltinHarness): Exclude<SignInAgent, "gh"> => (harness === "claude_code" ? "claude" : harness);

/// A sign-in's name: its agent's own, as the picker has it.
export const signInLabel = (agent: SignInAgent): string => {
  const harness = harnessOfSignIn(agent);
  return harness ? agentLabel(harness) : "GitHub";
};

/// An agent's own login, run on `server`: its link, and the code to type there
/// for a device flow. Claude's code comes back the other way, through `finish`.
export const agentLogin = {
  start: (server: ServerId, agent: SignInAgent) => invokeNewer<{ url: string; code?: string }>("agent_login_start", { agent }, server),
  finish: (server: ServerId, code: string) => invokeNewer<null>("agent_login_finish", { code }, server),
  wait: (server: ServerId) => invokeNewer<boolean>("agent_login_wait", {}, server),
  cancel: (server: ServerId) => invokeNewer<null>("agent_login_cancel", {}, server).catch(() => null),
};

export type SignIns = Record<SignInAgent, string | null>;

const KEPT = "dray.cloudSignIns";

/// `server`'s sign-ins as last read in full, kept across launches: a machine
/// asleep answers nothing, and is no less signed in for it.
export const keptSignIns = (server: ServerId): SignIns | null =>
  readLocalStorage<Record<string, SignIns>>(KEPT, {})[server] ?? null;

/// Who each agent on `server` is signed in as, by agent; null where signed out.
/// A read that fails answers what was last read in full, where there is one.
export async function signedIn(server: ServerId): Promise<SignIns> {
  let failed = false;
  const fail = <T>(fallback: T) => () => ((failed = true), fallback);
  const [accounts, integrations] = await Promise.all([
    invoke<AgentAccounts[]>("agent_accounts", { cwd: "" }, server).catch(fail([] as AgentAccounts[])),
    invoke<IntegrationsView>("get_integrations", {}, server).catch(fail(null)),
  ]);
  const who = (harness: string) => {
    const account = accounts.find((a) => a.harness === harness)?.accounts.find((a) => a.state === "logged_in");
    return account ? (account.detail ?? account.label) : null;
  };
  const read: SignIns = {
    claude: who("claude_code"),
    codex: who("codex"),
    gh: integrations?.github?.userName ?? null,
    grok: who("grok"),
    fx: who("fx"),
    pi: who("pi"),
    omp: who("omp"),
    opencode: who("opencode"),
    antigravity: who("antigravity"),
  };
  if (failed) return keptSignIns(server) ?? read;
  writeLocalStorage(KEPT, { ...readLocalStorage<Record<string, SignIns>>(KEPT, {}), [server]: read });
  return read;
}

/// Moves `bot` from its server to `to`: packed there, carried by this app,
/// made anew on `to`. The old one is deleted where it has no unsettled task,
/// and otherwise stays for them with its routines paused.
export async function moveBot(bot: Bot, from: ServerId, to: ServerId): Promise<{ bot: Bot; left: BotLeft }> {
  // Both ends do work, so a sleeping cloud machine on either is woken first.
  await Promise.all([wakeIfAsleep(from), wakeIfAsleep(to)]);
  const packed = await invokeNewer<BotExport>("export_bot", { id: bot.id }, from);
  let landed: string;
  try {
    landed = await invoke<string>("carry_bot", { from, to, path: packed.path }, LOCAL);
  } catch (e) {
    void invoke("drop_bot_export", { path: packed.path }, from).catch(() => {});
    throw e;
  }
  let made: Bot;
  try {
    made = await invokeNewer<Bot>("import_bot", { path: landed }, to);
  } catch (e) {
    void invoke("drop_bot_export", { path: landed }, to).catch(() => {});
    void invoke("drop_bot_export", { path: packed.path }, from).catch(() => {});
    throw e;
  }
  const left = await invokeNewer<BotLeft>("leave_bot", { id: bot.id, export: packed.path }, from);
  return { bot: made, left };
}
