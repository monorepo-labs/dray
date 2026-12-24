import { useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { boatAsleep, resumeBoat } from "@/lib/boat";
import { compareVersions } from "@/lib/changelog";
import type { BoatTarget } from "@/lib/boatWarm";
import { channel } from "@/lib/channel";
import { githubSlug, setCloudPick, type PlaceIo } from "@/lib/cloud";
import { projectKey } from "@/lib/projectGroups";
import { nameProviders, remoteServers, serverConnected, subscribeServers } from "@/lib/servers";
import { invokeNewer, serverOlderThan, ServerTooOld, SINCE } from "@/lib/serverUpdate";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";
import type {
  AutoRebuild,
  BoatAccount,
  BoatBase,
  BoatHome,
  BoatSizes,
  GithubRepo,
  Project,
  Provider,
  SandboxAccount,
  SandboxPlugin,
  SetupSave,
  SignedIn,
  SignInProgress,
  SignIns,
  UpdateChannel,
} from "@/types/events";

/// Bring your own sandbox (#1861): a new task in a project picked for a
/// sandbox account gets a sandbox of its own there — Boat, Instabox, Agent37
/// or E2B — made by the server holding that account's key: This Mac, or one
/// Settings › Sandboxes keeps it on. The machine is a server marked `cloud`
/// like a Cloud task's, so it is kept, woken and dropped the same way; one
/// another server made is reached through that server (#1957).

/// A built-in provider's id, or an installed plugin's (#2247).
export type SandboxProvider = Provider;

/// The built-in providers, in the order Settings and the composer draw them.
export const PROVIDERS: SandboxProvider[] = ["boat", "instabox", "agent37", "e2b"];

const LABELS: Record<string, string> = { boat: "Boat", instabox: "Instabox", agent37: "Agent37", e2b: "E2B" };

export const providerLabel = (p: SandboxProvider): string => LABELS[p] ?? plugins.find((a) => a.id === p)?.name ?? p;

/// An installed plugin, and the servers holding it: a plugin is a
/// server's own, so its key can be kept only on one of those.
/// A plugin by id across servers, with each server's own copy, since two
/// servers can hold different commits of it.
export type InstalledPlugin = SandboxPlugin & { servers: ServerId[]; copies: Partial<Record<ServerId, SandboxPlugin>> };

let plugins: InstalledPlugin[] = [];

/// Every provider a server here can connect: the built-ins, then plugins by id.
let providers: SandboxProvider[] = PROVIDERS;

export const isPlugin = (p: SandboxProvider) => !PROVIDERS.includes(p);

export const pluginOf = (p: SandboxProvider): InstalledPlugin | undefined => plugins.find((a) => a.id === p);

/// One connected account, by the id every `boat_*` call's `provider` takes:
/// the provider's own for its first account, as every key from before
/// several were kept is, else `boat-1a2b3c4d`.
export type SandboxId = string;

/// A built-in's id or a plugin's: lowercase letters and digits, never `-`,
/// which splits the slot off.
const ID = /^([a-z][a-z0-9]{1,31})(-[0-9a-f]{8})?$/;

/// The words a machine pick already means, which no plugin may take.
const RESERVED = ["cloud", "here", "local", "plugin", "sandbox", "this", "none"];

export const isSandboxId = (id: string): id is SandboxId => ID.test(id) && !RESERVED.includes(id.split("-")[0]);

export const providerOf = (id: SandboxId): SandboxProvider => id.split("-")[0] as SandboxProvider;

/// One account a server here holds a key for.
export type ConnectedSandbox = {
  id: SandboxId;
  provider: SandboxProvider;
  account: BoatAccount;
  /// The server whose key it is: where its tasks start and its sizes live.
  key: ServerId;
};

const NONE: BoatAccount = { connected: false, login: null, org: null, error: null };

/// The sizes each account's plan starts and the one new tasks get, or null
/// before they are read or from a server before sizes.
let sizesNow: Record<SandboxId, BoatSizes | null> = {};
/// Every connected account, in provider order. Replaced whole on every
/// change, so a hook reading it re-renders.
let list: ConnectedSandbox[] = [];
/// Whether the servers have been asked once, so a page can tell none from not yet.
let read = false;
let started = false;
const changed = channel<void>();

/// A call naming account `id`, refused on a server too old to act on it: one
/// from before the other providers reads no `provider` and acts on Boat, one
/// from before several accounts refuses an account's id. The first Boat
/// account's calls send none, as every app before did.
function call<T>(id: SandboxId, cmd: string, args: Record<string, unknown>, server: ServerId): Promise<T> {
  if (id === "boat") return invokeNewer<T>(cmd, args, server);
  const since = isSandboxId(id) && id.includes("-") ? SINCE.sandboxAccounts : SINCE.sandboxes;
  if (server !== LOCAL && serverOlderThan(server, since)) return Promise.reject(new ServerTooOld(server));
  return invokeNewer<T>(cmd, { ...args, provider: id }, server);
}

/// The servers that could hold a key and can be asked now: This Mac and
/// every server added here, never a task's machine.
function keyCandidates(): ServerId[] {
  const remotes = remoteServers().filter((s) => s.on && !s.cloud && !s.via).map((s) => s.id);
  return [LOCAL, ...remotes].filter(serverConnected);
}

/// The accounts one server holds keys for. A server from before several
/// accounts is asked for each provider's one, as before.
async function accountsOn(server: ServerId): Promise<{ id: SandboxId; provider: SandboxProvider; account: BoatAccount }[]> {
  if (server === LOCAL || !serverOlderThan(server, SINCE.sandboxAccounts)) {
    const found = await invokeNewer<SandboxAccount[]>("sandbox_accounts", {}, server).catch(() => null);
    if (found) return found.filter((a) => isSandboxId(a.id));
  }
  const read = await Promise.all(PROVIDERS.map((p) => call<BoatAccount>(p, "boat_account", {}, server).catch(() => NONE)));
  return PROVIDERS.map((p, i) => ({ id: p, provider: p, account: read[i] })).filter((a) => a.account.connected);
}

/// Finds every connected account again, after a connect, a remove or a
/// server coming up. Where two servers hold one id, the one Settings keeps
/// it on wins, else the first asked. Callers while one runs share the one after
/// it, since it may have asked before the change they came for.
let finding: Promise<ConnectedSandbox[]> | null = null;
let following: Promise<ConnectedSandbox[]> | null = null;

export function refreshSandboxes(): Promise<ConnectedSandbox[]> {
  if (finding) {
    const again = () => {
      following = null;
      return refreshSandboxes();
    };
    return (following ??= finding.then(again, again));
  }
  finding = findSandboxes().finally(() => (finding = null));
  return finding;
}

async function findSandboxes(): Promise<ConnectedSandbox[]> {
  const candidates = keyCandidates();
  const [held, installed] = await Promise.all([
    Promise.all(candidates.map((server) => accountsOn(server).catch(() => []))),
    // A server from before plugins answers `unknown command`: none there.
    Promise.all(candidates.map((server) => invoke<SandboxPlugin[]>("sandbox_plugins", {}, server).catch(() => []))),
  ]);
  const byId = new Map<string, InstalledPlugin>();
  candidates.forEach((server, i) => {
    for (const a of installed[i]) {
      const had = byId.get(a.id);
      byId.set(
        a.id,
        had
          ? { ...had, servers: [...had.servers, server], copies: { ...had.copies, [server]: a } }
          : { ...a, servers: [server], copies: { [server]: a } },
      );
    }
  });
  plugins = [...byId.values()].sort((a, b) => a.id.localeCompare(b.id));
  providers = [...PROVIDERS, ...plugins.map((a) => a.id)];
  nameProviders(Object.fromEntries(plugins.map((a) => [a.id, a.name])));
  heldOn = Object.fromEntries(candidates.map((server, i) => [server, [...new Set(held[i].map((a) => a.provider))]]));
  const found = new Map<SandboxId, ConnectedSandbox>();
  candidates.forEach((key, i) => {
    for (const a of held[i]) {
      const had = found.get(a.id);
      if (!had || (had.key !== boatServer(a.id) && key === boatServer(a.id))) found.set(a.id, { ...a, key });
    }
  });
  const order = (p: SandboxProvider) => (isPlugin(p) ? PROVIDERS.length : PROVIDERS.indexOf(p));
  const rank = (s: ConnectedSandbox) => order(s.provider) * 2 + (s.id === s.provider ? 0 : 1);
  list = [...found.values()].sort((a, b) => rank(a) - rank(b) || a.id.localeCompare(b.id));
  read = true;
  changed.emit();
  for (const s of list) void refreshBoatSizes(s.id);
  return list;
}

/// Account `id`'s connection after finding every account again.
export async function refreshBoatAccount(id: SandboxId = "boat"): Promise<BoatAccount> {
  return (await refreshSandboxes()).find((s) => s.id === id)?.account ?? NONE;
}

/// Connects `key` on `server` as an account of `provider`'s: a new one, or
/// the one it was before a remove. The server names it, since only it knows
/// every account it holds.
export async function addSandbox(provider: SandboxProvider, server: ServerId, key: string): Promise<SandboxId> {
  if (server !== LOCAL && serverOlderThan(server, SINCE.sandboxAccounts)) throw new ServerTooOld(server);
  const added = await invokeNewer<SandboxAccount>("sandbox_add", { key, provider }, server);
  void refreshSandboxes();
  return added.id;
}

const connected = (id: SandboxId) => list.find((s) => s.id === id && s.account.connected);

/// The server holding the key account `id`'s tasks start with.
export const boatKeyServer = (id: SandboxId = "boat"): ServerId => connected(id)?.key ?? LOCAL;

/// Reads account `id`'s sizes again: on connect, on the machine menu opening,
/// after a start fails, since a refused size moves the saved one.
export async function refreshBoatSizes(id: SandboxId = "boat"): Promise<void> {
  const s = connected(id);
  if (!s) return;
  const next = await call<BoatSizes>(id, "boat_sizes", {}, s.key).catch(() => sizesNow[id] ?? null);
  sizesNow = { ...sizesNow, [id]: next };
  changed.emit();
}

export function useBoatSizes(id: SandboxId = "boat"): BoatSizes | null {
  return useSyncExternalStore(subscribe, () => sizesNow[id] ?? null);
}

export function useSandboxSizes(): Record<SandboxId, BoatSizes | null> {
  return useSyncExternalStore(subscribe, () => sizesNow);
}

/// The size account `id`'s next task gets, kept by the key's server so its
/// bots' tasks get it too.
export function setBoatSize(size: string, id: SandboxId = "boat") {
  const now = sizesNow[id];
  if (now) sizesNow = { ...sizesNow, [id]: { ...now, picked: size } };
  changed.emit();
  void call(id, "boat_set_size", { size }, boatKeyServer(id)).catch(() => refreshBoatSizes(id));
}

function subscribe(listener: () => void): () => void {
  if (!started) {
    started = true;
    // Asked again whenever the servers that can be asked change: the list
    // loads after launch, and one holding a key may connect late or come back.
    let asked = "";
    const ask = () => {
      const now = keyCandidates().join("\n");
      if (now === asked) return;
      asked = now;
      void refreshSandboxes();
    };
    subscribeServers(ask);
    ask();
    // `dray plugin add` and `rm` change a server's plugins behind the app.
    void listen("plugins_changed", () => void refreshSandboxes()).catch(() => {});
  }
  return changed.subscribe(listener);
}

export function useBoatAccount(id: SandboxId = "boat"): BoatAccount {
  return useSyncExternalStore(subscribe, () => connected(id)?.account ?? NONE);
}

/// Every connected account, for Settings and the composer's machine picker.
export function useSandboxAccounts(): ConnectedSandbox[] {
  return useSyncExternalStore(subscribe, () => list);
}

export function useSandboxesRead(): boolean {
  return useSyncExternalStore(subscribe, () => read);
}

/// The built-in providers and every plugin a server here has installed.
export function useSandboxProviders(): SandboxProvider[] {
  return useSyncExternalStore(subscribe, () => providers);
}

let heldOn: Partial<Record<ServerId, SandboxProvider[]>> = {};
const NO_PROVIDERS: SandboxProvider[] = [];

/// The providers `server` itself holds a key for, never another server's,
/// for a page about one server's plugins.
export function useProvidersOn(server: ServerId): SandboxProvider[] {
  return useSyncExternalStore(subscribe, () => heldOn[server] ?? NO_PROVIDERS);
}

export function useSandboxPlugins(): InstalledPlugin[] {
  return useSyncExternalStore(subscribe, () => plugins);
}

/// What each account is called: its org, else who the key is, else its
/// provider; a second account answering the same is numbered.
export function sandboxNames(all: ConnectedSandbox[]): Record<SandboxId, string> {
  const names: Record<SandboxId, string> = {};
  const seen = new Map<string, number>();
  for (const s of all) {
    const base = s.account.org ?? s.account.login ?? providerLabel(s.provider);
    const key = `${s.provider}\n${base}`;
    const n = (seen.get(key) ?? 0) + 1;
    seen.set(key, n);
    names[s.id] = n === 1 ? base : `${base} ${n}`;
  }
  return names;
}

/// How the composer names account `id`: its provider, with the account's
/// own name only where two accounts share that provider ("Boat · Acme").
export function sandboxLabel(id: SandboxId, all: ConnectedSandbox[] = list): string {
  const provider = providerOf(id);
  if (all.filter((s) => s.provider === provider).length < 2) return providerLabel(provider);
  return `${providerLabel(provider)} · ${sandboxNames(all)[id] ?? providerLabel(provider)}`;
}

/// Which projects send new tasks to the first Boat account, by project key,
/// as Cloud's picks are; and to any other account, by project key, apart, so
/// an app from before the others reads its Boat picks as it left them.
const PICKS = "dray.boatPicks";
const OTHER_PICKS = "dray.sandboxPicks";
let picks: string[] = readLocalStorage<string[]>(PICKS, []);
let otherPicks: Record<string, SandboxId> = readLocalStorage<Record<string, SandboxId>>(OTHER_PICKS, {});
/// Both, as one value a hook can hold.
let pickState = { picks, otherPicks };

/// The account a project's new tasks go to, or null for none.
export function sandboxPicked(key: string): SandboxId | null {
  if (picks.includes(key)) return "boat";
  const other = otherPicks[key];
  return other && isSandboxId(other) ? other : null;
}

export function boatPicked(key: string): boolean {
  return sandboxPicked(key) === "boat";
}

export function useBoatPicks(): typeof pickState {
  return useSyncExternalStore(subscribe, () => pickState);
}

/// Picks account `id` for a project's new tasks, or none. Every account and
/// Cloud are one choice of where a task runs, so picking one drops the rest.
export function setSandboxPick(key: string, id: SandboxId | null) {
  if (id) setCloudPick(key, false);
  if (sandboxPicked(key) === id) return;
  picks = id === "boat" ? [...picks.filter((k) => k !== key), key] : picks.filter((k) => k !== key);
  const { [key]: _, ...rest } = otherPicks;
  otherPicks = id && id !== "boat" ? { ...rest, [key]: id } : rest;
  writeLocalStorage(PICKS, picks);
  writeLocalStorage(OTHER_PICKS, otherPicks);
  pickState = { picks, otherPicks };
  changed.emit();
}

export function setBoatPick(key: string, on: boolean) {
  if (on) setSandboxPick(key, "boat");
  else if (boatPicked(key)) setSandboxPick(key, null);
}

/// The account a new task in `path` gets a machine of its own on: picked
/// for its project, on GitHub, and connected on a server here. Null where it
/// starts elsewhere.
export function sandboxOf(projects: Project[], path: string | null): SandboxId | null {
  const project = path ? projects.find((p) => p.path === path) : undefined;
  if (!project || !githubSlug(project.remote)) return null;
  const id = sandboxPicked(projectKey(project));
  return id && connected(id) ? id : null;
}

export function onBoat(projects: Project[], path: string | null): boolean {
  return sandboxOf(projects, path) !== null;
}

/// The machine a new task in `path` would start on its account, or null
/// where it starts elsewhere.
export function boatTarget(projects: Project[], path: string | null): BoatTarget | null {
  const remote = path ? projects.find((p) => p.path === path)?.remote : undefined;
  const id = sandboxOf(projects, path);
  if (!path || !remote || !id) return null;
  return { cwd: path, remote, size: sizesNow[id]?.picked ?? null, key: boatKeyServer(id), provider: id };
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/// How long a machine another server made may take to be relayed here: its
/// share list moving, then the relay's first welcome.
const RELAY_WAIT = 90_000;

/// How long This Mac's own connection to a machine it was just handed may take
/// to come up before the machine is woken instead.
const DIAL_WAIT = 5_000;

/// What `read` makes of the server list once it answers, or its last word after `ms`.
function onceServers<T>(read: () => T | undefined, ms: number): Promise<T | undefined> {
  return new Promise((resolve) => {
    let stop = () => {};
    const finish = () => {
      clearTimeout(timer);
      stop();
      resolve(read());
    };
    const timer = setTimeout(finish, ms);
    stop = subscribeServers(() => {
      if (read() !== undefined) finish();
    });
    if (read() !== undefined) finish();
  });
}

/// Machine `id` of `parent`, once its relayed connection here is up.
async function relayedMachine(parent: ServerId, id: string): Promise<ServerId> {
  const found = await onceServers(
    () => remoteServers().find((s) => s.via === parent && s.viaMachine === id && s.status === "connected"),
    RELAY_WAIT,
  );
  if (!found) throw new Error("its machine never answered here");
  return found.id;
}

/// Machine `id`, saved by `server`, as this app reaches it: relayed from a
/// remote server, or for This Mac's own once the app has read the row and
/// connected. A machine just handed over is up, and the connection to it comes
/// up by itself: `resume_boat` would drop that one and dial again, so it is
/// only for a machine that reads asleep, refused the dial, or never answered.
export async function machineHere(server: ServerId, id: string): Promise<ServerId> {
  if (server !== LOCAL) return relayedMachine(server, id);
  const up = await onceServers(() => {
    const row = remoteServers().find((s) => s.id === id);
    if (!row) return undefined;
    if (boatAsleep(row) || row.status === "disconnected") return false;
    return row.status === "connected" || undefined;
  }, DIAL_WAIT);
  if (up) return id;
  for (let i = 0; ; i++) {
    try {
      await resumeBoat(id);
      return id;
    } catch (e) {
      if (i >= 20 || !String(e).includes("no such server")) throw e;
      await wait(500);
    }
  }
}

/// Placement's calls for a task machine on account `account`.
export function sandboxIo(account: SandboxId): PlaceIo {
  return {
    start: async (slug) => {
      const server = boatKeyServer(account);
      // Before #1957 a server kept its Boat machines to itself: one made there
      // would never reach this app.
      if (server !== LOCAL && serverOlderThan(server, SINCE.boatRelay)) throw new ServerTooOld(server);
      const size = sizesNow[account]?.picked ?? null;
      const id = await call<string>(account, "boat_start_machine", { repo: slug, size }, server).catch((e) => {
        void refreshBoatSizes(account);
        throw e;
      });
      return machineHere(server, id).catch((e) => {
        if (server !== LOCAL) void invoke("boat_drop", { id }, server).catch(() => {});
        throw e;
      });
    },
    clone: (server, slug) => invoke<Project[]>("clone_github_repo", { slug }, server),
    drop: (server) => invoke<void>("drop_cloud_machine", { id: server }, LOCAL),
  };
}

export const boatIo: PlaceIo = sandboxIo("boat");

/// The server Settings › Sandboxes holds account `id`'s key on: This Mac, or
/// a server a bot lives on. Kept per app; a server since removed reads as This Mac.
const serverKey = (id: SandboxId) => (id === "boat" ? "dray.boatServer" : `dray.sandboxServer.${id}`);

export function boatServer(id: SandboxId = "boat"): ServerId {
  return readLocalStorage<ServerId>(serverKey(id), LOCAL);
}

export function setBoatServer(server: ServerId, id: SandboxId = "boat") {
  writeLocalStorage(serverKey(id), server);
  void refreshSandboxes();
}

/// An agent Settings › Sandboxes signs in on Boat, by `login.sh`'s name.
export type BoatAgent = "claude" | "codex" | "gh" | "grok" | "fx" | "pi" | "omp" | "opencode" | "antigravity";

const PLANS: Record<string, string> = { prolite: "Pro Lite", promax: "Pro Max", edu_plus: "Edu Plus", edu_pro: "Edu Pro" };

/// A sign-in row's detail, "Plus · a@b.dev" as Paper has it, from what the agent's CLI reported.
export function signedInDetail(signed: SignedIn | null | undefined): string {
  if (!signed) return "Not signed in";
  const plan = signed.plan && (PLANS[signed.plan] ?? signed.plan[0].toUpperCase() + signed.plan.slice(1).replace(/_/g, " "));
  return [signed.method, plan, signed.who].filter(Boolean).join(" · ") || "Signed in";
}

const apis = new Map<SandboxId, ReturnType<typeof makeApi>>();

/// The Sandboxes page's calls for account `id`, on the server holding its
/// key. One object per account, so an effect can depend on it.
export function sandboxApi(id: SandboxId) {
  let api = apis.get(id);
  if (!api) apis.set(id, (api = makeApi(id)));
  return api;
}

function makeApi(p: SandboxId) {
  return {
    account: (server: ServerId) => call<BoatAccount>(p, "boat_account", {}, server),
    connect: (server: ServerId, key: string) => call<BoatAccount>(p, "boat_connect", { key }, server),
    disconnect: (server: ServerId) => call<null>(p, "boat_disconnect", {}, server),
    signIns: (server: ServerId) => call<SignIns>(p, "boat_sign_ins", {}, server),
    signInStart: (server: ServerId, agent: BoatAgent) => call<SignInProgress>(p, "boat_sign_in_start", { agent }, server),
    signInKey: (server: ServerId, agent: BoatAgent, auth: string, keyProvider: string | null, key: string) =>
      call<SignInProgress>(p, "boat_sign_in_key", { agent, auth, keyProvider, key }, server),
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
    updateAgents: (server: ServerId, repo: string) => call<BoatBase>(p, "boat_base_update_agents", { repo }, server),
    updateHomeAgents: (server: ServerId) => call<BoatHome>(p, "boat_home_update_agents", {}, server),
    homeConnect: (server: ServerId) => call<string>(p, "boat_home_connect", {}, server),
    homeDisconnect: (server: ServerId) => call<null>(p, "boat_home_disconnect", {}, server),
    homeAcpBegin: (server: ServerId, agent: string) => call<null>(p, "boat_home_acp_begin", { agent }, server),
    homeAcpFinish: (server: ServerId, agent: string) => call<SignIns>(p, "boat_home_acp_finish", { agent }, server),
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

/// Whether a newer version of an agent on a base or the sign-ins sandbox is
/// out, as its server's daily check last found. Unread or from an older
/// server, no.
export const agentsBehind = (on: Pick<BoatBase, "agents"> | null | undefined): boolean => !!on?.agents?.behind.length;

/// Whether to offer Update agents on the sign-ins sandbox: one behind, or one
/// never read. The daily check reads it only with the switch on, and it has no
/// menu to ask from. An older server says nothing at all and gets no offer.
export const offersHomeAgents = (home: BoatHome | null | undefined): boolean =>
  !!home?.exists && !home.updating && (home.agents === null || agentsBehind(home));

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
