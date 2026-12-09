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
  SetupSave,
  SignedIn,
  SignInProgress,
  SignIns,
  UpdateChannel,
} from "@/types/events";

/// Bring your own Boat (#1861): a new task in a project picked for Boat gets
/// a sandbox of its own on the reader's Boat account, made by the server
/// holding the key — This Mac, or one Settings › Sandboxes keeps it on. The
/// machine is a server marked `cloud` like a Cloud task's, so it is kept,
/// woken and dropped the same way; one another server made is reached
/// through that server (#1957).

const NONE: BoatAccount = { connected: false, login: null, error: null };
let account: BoatAccount = NONE;
/// The server whose key `account` is: where Boat tasks start and sizes live.
let keyServer: ServerId = LOCAL;
let started = false;
const changed = channel<void>();

/// The servers that could hold the key and can be asked now, the one Settings
/// › Sandboxes names first: This Mac and every server added here, never a
/// task's machine.
function keyCandidates(): ServerId[] {
  const remotes = remoteServers().filter((s) => s.on && !s.cloud && !s.via).map((s) => s.id);
  return [...new Set([boatServer(), LOCAL, ...remotes])].filter(serverConnected);
}

/// Finds the server holding a Boat key again, after a connect, a remove or a
/// server coming up, asking each as Settings › Projects does.
export async function refreshBoatAccount(): Promise<BoatAccount> {
  const candidates = keyCandidates();
  const read = await Promise.all(candidates.map((id) => invokeNewer<BoatAccount>("boat_account", {}, id).catch(() => null)));
  const at = read.findIndex((a) => a?.connected);
  account = at >= 0 ? read[at]! : NONE;
  keyServer = at >= 0 ? candidates[at] : LOCAL;
  changed.emit();
  if (account.connected) void refreshBoatSizes();
  return account;
}

/// The server holding the key the composer's Boat row starts tasks with.
export const boatKeyServer = (): ServerId => keyServer;

/// The sizes the key's Boat plan starts and the one new tasks get, or null
/// before they are read or from a server before sizes.
let sizes: BoatSizes | null = null;

/// Reads them again: on connect, on the machine menu opening, after a start
/// fails, since a refused size moves the saved one.
export async function refreshBoatSizes(): Promise<void> {
  sizes = await invoke<BoatSizes>("boat_sizes", {}, keyServer).catch(() => sizes);
  changed.emit();
}

export function useBoatSizes(): BoatSizes | null {
  return useSyncExternalStore(subscribe, () => sizes);
}

/// The size the next Boat task gets, kept by the key's server so its bots'
/// tasks get it too.
export function setBoatSize(size: string) {
  if (sizes) sizes = { ...sizes, picked: size };
  changed.emit();
  void invoke("boat_set_size", { size }, keyServer).catch(() => refreshBoatSizes());
}

function subscribe(listener: () => void): () => void {
  if (!started) {
    started = true;
    // Asked again whenever the servers that can be asked change: the list
    // loads after launch, and the one holding the key may connect late or
    // come back.
    let asked: string | null = null;
    const ask = () => {
      const now = keyCandidates().join("\n");
      if (now === asked) return;
      asked = now;
      void refreshBoatAccount();
    };
    subscribeServers(ask);
    ask();
  }
  return changed.subscribe(listener);
}

export function useBoatAccount(): BoatAccount {
  return useSyncExternalStore(subscribe, () => account);
}

/// Which projects send new tasks to Boat, by project key, as Cloud's picks are.
const PICKS = "dray.boatPicks";
let picks: string[] = readLocalStorage<string[]>(PICKS, []);

export function boatPicked(key: string): boolean {
  return picks.includes(key);
}

export function useBoatPicks(): string[] {
  return useSyncExternalStore(subscribe, () => picks);
}

/// Picks Boat for a project's new tasks, or takes it back. Boat and Cloud are
/// one choice of where a task runs, so picking one drops the other.
export function setBoatPick(key: string, on: boolean) {
  if (on) setCloudPick(key, false);
  if (boatPicked(key) === on) return;
  picks = on ? [...picks, key] : picks.filter((k) => k !== key);
  writeLocalStorage(PICKS, picks);
  changed.emit();
}

/// Whether a new task in `path` gets a Boat machine of its own: Boat picked
/// for its project, on GitHub, with a server here holding a Boat key.
export function onBoat(projects: Project[], path: string | null): boolean {
  const project = path ? projects.find((p) => p.path === path) : undefined;
  return !!project && !!githubSlug(project.remote) && account.connected && boatPicked(projectKey(project));
}

/// The machine a new task in `path` would start on Boat, or null where it
/// starts elsewhere.
export function boatTarget(projects: Project[], path: string | null): BoatTarget | null {
  const remote = path ? projects.find((p) => p.path === path)?.remote : undefined;
  if (!path || !remote || !onBoat(projects, path)) return null;
  return { cwd: path, remote, size: sizes?.picked ?? null, key: keyServer };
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

export const boatIo: PlaceIo = {
  start: async (slug) => {
    const server = keyServer;
    // Before #1957 a server kept its Boat machines to itself: one made there
    // would never reach this app.
    if (server !== LOCAL && serverOlderThan(server, SINCE.boatRelay)) throw new ServerTooOld(server);
    const id = await invokeNewer<string>("boat_start_machine", { repo: slug, size: sizes?.picked ?? null }, server).catch((e) => {
      void refreshBoatSizes();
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

/// The server Settings › Sandboxes holds the key on: This Mac, or a server a
/// bot lives on. Kept per app; a server since removed reads as This Mac.
const SERVER = "dray.boatServer";

export function boatServer(): ServerId {
  return readLocalStorage<ServerId>(SERVER, LOCAL);
}

export function setBoatServer(server: ServerId) {
  writeLocalStorage(SERVER, server);
  void refreshBoatAccount();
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

/// The Sandboxes page's calls, on the server holding the key.
export const boatApi = {
  account: (server: ServerId) => invokeNewer<BoatAccount>("boat_account", {}, server),
  connect: (server: ServerId, key: string) => invokeNewer<BoatAccount>("boat_connect", { key }, server),
  disconnect: (server: ServerId) => invokeNewer<null>("boat_disconnect", {}, server),
  signIns: (server: ServerId) => invokeNewer<SignIns>("boat_sign_ins", {}, server),
  signInStart: (server: ServerId, agent: BoatAgent) => invokeNewer<SignInProgress>("boat_sign_in_start", { agent }, server),
  signInProgress: (server: ServerId) => invokeNewer<SignInProgress | null>("boat_sign_in_progress", {}, server),
  signInCode: (server: ServerId, code: string) => invokeNewer<null>("boat_sign_in_code", { code }, server),
  signInCancel: (server: ServerId) => invokeNewer<null>("boat_sign_in_cancel", {}, server),
  githubRepos: (server: ServerId) => invokeNewer<GithubRepo[]>("boat_github_repos", {}, server),
  bases: (server: ServerId) => invokeNewer<BoatBase[]>("boat_bases", {}, server),
  saveSetup: (server: ServerId, repo: string, setup: SetupSave) =>
    invokeNewer<BoatBase>("boat_base_save_setup", { repo, setup }, server),
  reveal: (server: ServerId, repo: string) => invokeNewer<Record<string, string>>("boat_base_reveal", { repo }, server),
  build: (server: ServerId, repo: string, current: boolean) => invokeNewer<BoatBase>("boat_base_build", { repo, current }, server),
  cancel: (server: ServerId, repo: string) => invokeNewer<BoatBase>("boat_base_cancel", { repo }, server),
  remove: (server: ServerId, repo: string) => invokeNewer<null>("boat_base_delete", { repo }, server),
  sizes: (server: ServerId) => invokeNewer<BoatSizes>("boat_sizes", {}, server),
  setSize: (server: ServerId, size: string) => invokeNewer<null>("boat_set_size", { size }, server),
  updateDray: (server: ServerId, repo: string, channel: UpdateChannel, atLeast: string) =>
    invokeNewer<BoatBase>("boat_base_update_dray", { repo, channel, atLeast }, server),
  setAuto: (server: ServerId, repo: string, auto: AutoRebuild | null) =>
    invokeNewer<BoatBase>("boat_base_set_auto", { repo, auto }, server),
  home: (server: ServerId) => invokeNewer<BoatHome>("boat_home", {}, server),
  updateHomeDray: (server: ServerId, channel: UpdateChannel, atLeast: string) =>
    invokeNewer<BoatHome>("boat_home_update_dray", { channel, atLeast }, server),
};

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
