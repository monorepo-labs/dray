import { useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { resumeBoat } from "@/lib/boat";
import { compareVersions } from "@/lib/changelog";
import type { BoatTarget } from "@/lib/boatWarm";
import { channel } from "@/lib/channel";
import { githubSlug, setCloudPick, type PlaceIo } from "@/lib/cloud";
import { projectKey } from "@/lib/projectGroups";
import { remoteServers, serverConnected, subscribeServers } from "@/lib/servers";
import { invokeNewer, serverOlderThan, ServerTooOld, SINCE } from "@/lib/serverUpdate";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type {
  AutoRebuild,
  BoatAccount,
  BoatBase,
  BoatHome,
  BoatSizes,
  GithubRepo,
  Project,
  Provider,
  SetupSave,
  SignedIn,
  SignInProgress,
  SignIns,
  UpdateChannel,
} from "@/types/events";

/// Bring your own sandbox (#1861): a new task in a project picked for a
/// provider gets a sandbox of its own on the reader's account there — Boat,
/// Instabox, Agent37 or E2B — made by the server holding that provider's key:
/// This Mac, or one Settings › Sandboxes keeps it on. The machine is a server
/// marked `cloud` like a Cloud task's, so it is kept, woken and dropped the
/// same way; one another server made is reached through that server (#1957).

export type SandboxProvider = Provider;

/// Every provider, in the order Settings and the composer draw them.
export const PROVIDERS: SandboxProvider[] = ["boat", "instabox", "agent37", "e2b"];

export const providerLabel = (p: SandboxProvider): string =>
  ({ boat: "Boat", instabox: "Instabox", agent37: "Agent37", e2b: "E2B" })[p];

const NONE: BoatAccount = { connected: false, login: null, error: null };

type Held = {
  account: BoatAccount;
  /// The server whose key `account` is: where tasks start and sizes live.
  key: ServerId;
  /// The sizes the key's plan starts and the one new tasks get, or null
  /// before they are read or from a server before sizes.
  sizes: BoatSizes | null;
};

const held: Record<SandboxProvider, Held> = {
  boat: { account: NONE, key: LOCAL, sizes: null },
  instabox: { account: NONE, key: LOCAL, sizes: null },
  agent37: { account: NONE, key: LOCAL, sizes: null },
  e2b: { account: NONE, key: LOCAL, sizes: null },
};
/// Replaced whole on every change, so a hook reading it re-renders.
let accounts: Record<SandboxProvider, BoatAccount> = { boat: NONE, instabox: NONE, agent37: NONE, e2b: NONE };
let started = false;
const changed = channel<void>();

/// A call naming `provider`, refused on a server from before the others came:
/// it would read no `provider` and act on Boat. Boat's calls send none, as
/// every app before did.
function call<T>(provider: SandboxProvider, cmd: string, args: Record<string, unknown>, server: ServerId): Promise<T> {
  if (provider === "boat") return invokeNewer<T>(cmd, args, server);
  if (server !== LOCAL && serverOlderThan(server, SINCE.sandboxes)) return Promise.reject(new ServerTooOld(server));
  return invokeNewer<T>(cmd, { ...args, provider }, server);
}

/// The servers that could hold `provider`'s key and can be asked now, the one
/// Settings › Sandboxes names first: This Mac and every server added here,
/// never a task's machine.
function keyCandidates(provider: SandboxProvider): ServerId[] {
  const remotes = remoteServers().filter((s) => s.on && !s.cloud && !s.via).map((s) => s.id);
  return [...new Set([boatServer(provider), LOCAL, ...remotes])].filter(serverConnected);
}

/// Finds the server holding `provider`'s key again, after a connect, a
/// remove or a server coming up, asking each as Settings › Projects does.
export async function refreshBoatAccount(provider: SandboxProvider = "boat"): Promise<BoatAccount> {
  const candidates = keyCandidates(provider);
  const read = await Promise.all(candidates.map((id) => call<BoatAccount>(provider, "boat_account", {}, id).catch(() => null)));
  const at = read.findIndex((a) => a?.connected);
  const h = held[provider];
  h.account = at >= 0 ? read[at]! : NONE;
  h.key = at >= 0 ? candidates[at] : LOCAL;
  accounts = { ...accounts, [provider]: h.account };
  changed.emit();
  if (h.account.connected) void refreshBoatSizes(provider);
  return h.account;
}

/// The server holding the key the composer's row for `provider` starts tasks with.
export const boatKeyServer = (provider: SandboxProvider = "boat"): ServerId => held[provider].key;

/// Reads `provider`'s sizes again: on connect, on the machine menu opening,
/// after a start fails, since a refused size moves the saved one.
export async function refreshBoatSizes(provider: SandboxProvider = "boat"): Promise<void> {
  const h = held[provider];
  h.sizes = await call<BoatSizes>(provider, "boat_sizes", {}, h.key).catch(() => h.sizes);
  sizesNow = { ...sizesNow, [provider]: h.sizes };
  changed.emit();
}

let sizesNow: Record<SandboxProvider, BoatSizes | null> = { boat: null, instabox: null, agent37: null, e2b: null };

export function useBoatSizes(provider: SandboxProvider = "boat"): BoatSizes | null {
  return useSyncExternalStore(subscribe, () => sizesNow[provider]);
}

export function useSandboxSizes(): Record<SandboxProvider, BoatSizes | null> {
  return useSyncExternalStore(subscribe, () => sizesNow);
}

/// The size `provider`'s next task gets, kept by the key's server so its
/// bots' tasks get it too.
export function setBoatSize(size: string, provider: SandboxProvider = "boat") {
  const h = held[provider];
  if (h.sizes) h.sizes = { ...h.sizes, picked: size };
  sizesNow = { ...sizesNow, [provider]: h.sizes };
  changed.emit();
  void call(provider, "boat_set_size", { size }, h.key).catch(() => refreshBoatSizes(provider));
}

function subscribe(listener: () => void): () => void {
  if (!started) {
    started = true;
    // Asked again whenever the servers that can be asked change: the list
    // loads after launch, and the one holding a key may connect late or
    // come back.
    const asked: Partial<Record<SandboxProvider, string>> = {};
    const ask = () => {
      for (const p of PROVIDERS) {
        const now = keyCandidates(p).join("\n");
        if (now === asked[p]) continue;
        asked[p] = now;
        void refreshBoatAccount(p);
      }
    };
    subscribeServers(ask);
    ask();
  }
  return changed.subscribe(listener);
}

export function useBoatAccount(provider: SandboxProvider = "boat"): BoatAccount {
  return useSyncExternalStore(subscribe, () => accounts[provider]);
}

/// Every provider's connection, for the composer's machine picker.
export function useSandboxAccounts(): Record<SandboxProvider, BoatAccount> {
  return useSyncExternalStore(subscribe, () => accounts);
}

/// Which projects send new tasks to Boat, by project key, as Cloud's picks
/// are; and to each other provider, by project key, apart, so an app from
/// before the others reads its Boat picks as it left them.
const PICKS = "dray.boatPicks";
const OTHER_PICKS = "dray.sandboxPicks";
let picks: string[] = readLocalStorage<string[]>(PICKS, []);
let otherPicks: Record<string, SandboxProvider> = readLocalStorage<Record<string, SandboxProvider>>(OTHER_PICKS, {});
/// Both, as one value a hook can hold.
let pickState = { picks, otherPicks };

/// The provider a project's new tasks go to, or null for none.
export function sandboxPicked(key: string): SandboxProvider | null {
  if (picks.includes(key)) return "boat";
  const other = otherPicks[key];
  return other && PROVIDERS.includes(other) ? other : null;
}

export function boatPicked(key: string): boolean {
  return sandboxPicked(key) === "boat";
}

export function useBoatPicks(): typeof pickState {
  return useSyncExternalStore(subscribe, () => pickState);
}

/// Picks `provider` for a project's new tasks, or none. Every provider and
/// Cloud are one choice of where a task runs, so picking one drops the rest.
export function setSandboxPick(key: string, provider: SandboxProvider | null) {
  if (provider) setCloudPick(key, false);
  if (sandboxPicked(key) === provider) return;
  picks = provider === "boat" ? [...picks.filter((k) => k !== key), key] : picks.filter((k) => k !== key);
  const { [key]: _, ...rest } = otherPicks;
  otherPicks = provider && provider !== "boat" ? { ...rest, [key]: provider } : rest;
  writeLocalStorage(PICKS, picks);
  writeLocalStorage(OTHER_PICKS, otherPicks);
  pickState = { picks, otherPicks };
  changed.emit();
}

export function setBoatPick(key: string, on: boolean) {
  if (on) setSandboxPick(key, "boat");
  else if (boatPicked(key)) setSandboxPick(key, null);
}

/// The provider a new task in `path` gets a machine of its own on: picked
/// for its project, on GitHub, with a server here holding that provider's
/// key. Null where it starts elsewhere.
export function sandboxOf(projects: Project[], path: string | null): SandboxProvider | null {
  const project = path ? projects.find((p) => p.path === path) : undefined;
  if (!project || !githubSlug(project.remote)) return null;
  const provider = sandboxPicked(projectKey(project));
  return provider && accounts[provider].connected ? provider : null;
}

export function onBoat(projects: Project[], path: string | null): boolean {
  return sandboxOf(projects, path) !== null;
}

/// The machine a new task in `path` would start on its provider, or null
/// where it starts elsewhere.
export function boatTarget(projects: Project[], path: string | null): BoatTarget | null {
  const remote = path ? projects.find((p) => p.path === path)?.remote : undefined;
  const provider = sandboxOf(projects, path);
  if (!path || !remote || !provider) return null;
  const h = held[provider];
  return { cwd: path, remote, size: h.sizes?.picked ?? null, key: h.key, provider };
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/// How long a machine another server made may take to be relayed here: its
/// share list moving, then the relay's first welcome.
const RELAY_WAIT = 90_000;

/// Machine `id` of `parent`, once its relayed connection here is up.
function relayedMachine(parent: ServerId, id: string): Promise<ServerId> {
  const find = () => remoteServers().find((s) => s.via === parent && s.viaMachine === id && s.status === "connected");
  return new Promise((resolve, reject) => {
    let stop = () => {};
    const timer = setTimeout(() => finish(), RELAY_WAIT);
    const finish = () => {
      clearTimeout(timer);
      stop();
      const found = find();
      if (found) resolve(found.id);
      else reject(new Error("its machine never answered here"));
    };
    stop = subscribeServers(() => {
      if (find()) finish();
    });
    if (find()) finish();
  });
}

/// Placement's calls for a task machine on `provider`.
export function sandboxIo(provider: SandboxProvider): PlaceIo {
  return {
    start: async (slug) => {
      const h = held[provider];
      const server = h.key;
      // Before #1957 a server kept its Boat machines to itself: one made there
      // would never reach this app.
      if (server !== LOCAL && serverOlderThan(server, SINCE.boatRelay)) throw new ServerTooOld(server);
      const id = await call<string>(provider, "boat_start_machine", { repo: slug, size: h.sizes?.picked ?? null }, server).catch((e) => {
        void refreshBoatSizes(provider);
        throw e;
      });
      if (server !== LOCAL) {
        return relayedMachine(server, id).catch((e) => {
          void invoke("boat_drop", { id }, server).catch(() => {});
          throw e;
        });
      }
      // The server saved the row; the app reads it on the next reload and then
      // connects, which `resume_boat` waits on.
      for (let i = 0; ; i++) {
        try {
          await resumeBoat(id);
          return id;
        } catch (e) {
          if (i >= 20 || !String(e).includes("no such server")) throw e;
          await wait(500);
        }
      }
    },
    clone: (server, slug) => invoke<Project[]>("clone_github_repo", { slug }, server),
    drop: (server) => invoke<void>("drop_cloud_machine", { id: server }, LOCAL),
  };
}

export const boatIo: PlaceIo = sandboxIo("boat");

/// The server Settings › Sandboxes holds `provider`'s key on: This Mac, or a
/// server a bot lives on. Kept per app; a server since removed reads as This Mac.
const serverKey = (provider: SandboxProvider) => (provider === "boat" ? "dray.boatServer" : `dray.sandboxServer.${provider}`);

export function boatServer(provider: SandboxProvider = "boat"): ServerId {
  return readLocalStorage<ServerId>(serverKey(provider), LOCAL);
}

export function setBoatServer(server: ServerId, provider: SandboxProvider = "boat") {
  writeLocalStorage(serverKey(provider), server);
  void refreshBoatAccount(provider);
}


/// An agent Settings › Sandboxes signs in on Boat, by `login.sh`'s name.
export type BoatAgent = "claude" | "codex" | "gh" | "grok" | "fx" | "pi" | "opencode" | "antigravity";

const PLANS: Record<string, string> = { prolite: "Pro Lite", promax: "Pro Max", edu_plus: "Edu Plus", edu_pro: "Edu Pro" };

/// A sign-in row's detail, "Plus · a@b.dev" as Paper has it, from what the agent's CLI reported.
export function signedInDetail(signed: SignedIn | null | undefined): string {
  if (!signed) return "Not signed in";
  const plan = signed.plan && (PLANS[signed.plan] ?? signed.plan[0].toUpperCase() + signed.plan.slice(1).replace(/_/g, " "));
  return [plan, signed.who].filter(Boolean).join(" · ") || "Signed in";
}

/// The Sandboxes page's calls for `provider`, on the server holding its key.
export function sandboxApi(p: SandboxProvider) {
  return {
    account: (server: ServerId) => call<BoatAccount>(p, "boat_account", {}, server),
    connect: (server: ServerId, key: string) => call<BoatAccount>(p, "boat_connect", { key }, server),
    disconnect: (server: ServerId) => call<null>(p, "boat_disconnect", {}, server),
    signIns: (server: ServerId) => call<SignIns>(p, "boat_sign_ins", {}, server),
    signInStart: (server: ServerId, agent: BoatAgent) => call<SignInProgress>(p, "boat_sign_in_start", { agent }, server),
    signInProgress: (server: ServerId) => call<SignInProgress | null>(p, "boat_sign_in_progress", {}, server),
    signInCode: (server: ServerId, code: string) => call<null>(p, "boat_sign_in_code", { code }, server),
    signInCancel: (server: ServerId) => call<null>(p, "boat_sign_in_cancel", {}, server),
    githubRepos: (server: ServerId) => call<GithubRepo[]>(p, "boat_github_repos", {}, server),
    bases: (server: ServerId) => call<BoatBase[]>(p, "boat_bases", {}, server),
    saveSetup: (server: ServerId, repo: string, setup: SetupSave) => call<BoatBase>(p, "boat_base_save_setup", { repo, setup }, server),
    reveal: (server: ServerId, repo: string) => call<Record<string, string>>(p, "boat_base_reveal", { repo }, server),
    build: (server: ServerId, repo: string, current: boolean) => call<BoatBase>(p, "boat_base_build", { repo, current }, server),
    cancel: (server: ServerId, repo: string) => call<BoatBase>(p, "boat_base_cancel", { repo }, server),
    log: (server: ServerId, repo: string, step: string) => call<string>(p, "boat_base_log", { repo, step }, server),
    remove: (server: ServerId, repo: string) => call<null>(p, "boat_base_delete", { repo }, server),
    sizes: (server: ServerId) => call<BoatSizes>(p, "boat_sizes", {}, server),
    setSize: (server: ServerId, size: string) => call<null>(p, "boat_set_size", { size }, server),
    updateDray: (server: ServerId, repo: string, channel: UpdateChannel, atLeast: string) =>
      call<BoatBase>(p, "boat_base_update_dray", { repo, channel, atLeast }, server),
    setAuto: (server: ServerId, repo: string, auto: AutoRebuild | null) => call<BoatBase>(p, "boat_base_set_auto", { repo, auto }, server),
    home: (server: ServerId) => call<BoatHome>(p, "boat_home", {}, server),
    updateHomeDray: (server: ServerId, channel: UpdateChannel, atLeast: string) =>
      call<BoatHome>(p, "boat_home_update_dray", { channel, atLeast }, server),
  };
}

export type SandboxApi = ReturnType<typeof sandboxApi>;

/// Boat's, as every caller before the others named it.
export const boatApi = sandboxApi("boat");

/// The newest Dray release on the app's channel, read by the app as a
/// server row's is. Null where GitHub couldn't be read.
export const latestDray = (channel: UpdateChannel) =>
  invoke<string | null>("latest_dray", { beta: channel === "beta" }, LOCAL).catch(() => null);

/// Whether a sandbox's Dray is older than `latest`. One that says none
/// predates saying, so is behind anything out.
export function drayBehind(have: string | null | undefined, latest: string | null): boolean {
  if (!latest) return false;
  return !have || compareVersions(have, latest) < 0;
}

/// A base's auto rebuild schedule, server side in UTC and here in the
/// reader's own day and time; `day` is Monday 0 to Sunday 6 either way.
const monday0 = (sunday0: number) => (sunday0 + 6) % 7;

/// The reader's local day and time as the server's UTC schedule, measured on
/// this week's dates, so a time crossing midnight moves the day with it.
export function autoToUtc(local: AutoRebuild, now = new Date()): AutoRebuild {
  const d = new Date(now);
  d.setHours(Math.floor(local.minute / 60), local.minute % 60, 0, 0);
  d.setDate(d.getDate() + local.day - monday0(d.getDay()));
  return { every: local.every, day: monday0(d.getUTCDay()), minute: d.getUTCHours() * 60 + d.getUTCMinutes() };
}

/// The server's UTC schedule as the reader's local day and time.
export function autoToLocal(utc: AutoRebuild, now = new Date()): AutoRebuild {
  const d = new Date(now);
  d.setUTCHours(Math.floor(utc.minute / 60), utc.minute % 60, 0, 0);
  d.setUTCDate(d.getUTCDate() + utc.day - monday0(d.getUTCDay()));
  return { every: utc.every, day: monday0(d.getDay()), minute: d.getHours() * 60 + d.getMinutes() };
}

export const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export const clockTime = (minute: number) =>
  `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;

/// A local schedule as a base row's subtitle says it: "Daily 03:00", "Mon 03:00".
export const autoLabel = (local: AutoRebuild) =>
  `${local.every === "daily" ? "Daily" : DAYS[local.day].slice(0, 3)} ${clockTime(local.minute)}`;
