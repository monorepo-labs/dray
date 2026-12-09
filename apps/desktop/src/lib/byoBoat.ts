import { useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { resumeBoat } from "@/lib/boat";
import { compareVersions } from "@/lib/changelog";
import { channel } from "@/lib/channel";
import { githubSlug, setCloudPick, type PlaceIo } from "@/lib/cloud";
import { projectKey } from "@/lib/projectGroups";
import { invokeNewer } from "@/lib/serverUpdate";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type {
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
/// a sandbox of its own on the reader's Boat account, made by This Mac's
/// server with the key it holds. The machine is a server marked `cloud` like
/// a Cloud task's, so it is kept, woken and dropped the same way.

const NONE: BoatAccount = { connected: false, login: null, error: null };
let account: BoatAccount = NONE;
let started = false;
const changed = channel<void>();

/// Reads This Mac's Boat connection again, after a connect or a remove.
export async function refreshBoatAccount(): Promise<BoatAccount> {
  account = await invoke<BoatAccount>("boat_account", {}, LOCAL).catch(() => NONE);
  changed.emit();
  if (account.connected) void refreshBoatSizes();
  return account;
}

/// The sizes This Mac's Boat plan starts and the one new tasks get, or null
/// before they are read or from a server before sizes.
let sizes: BoatSizes | null = null;

/// Reads them again: on connect, on the machine menu opening, after a start
/// fails, since a refused size moves the saved one.
export async function refreshBoatSizes(): Promise<void> {
  sizes = await invoke<BoatSizes>("boat_sizes", {}, LOCAL).catch(() => sizes);
  changed.emit();
}

export function useBoatSizes(): BoatSizes | null {
  return useSyncExternalStore(subscribe, () => sizes);
}

/// The size the next Boat task gets, kept by This Mac's server so its bots'
/// tasks get it too.
export function setBoatSize(size: string) {
  if (sizes) sizes = { ...sizes, picked: size };
  changed.emit();
  void invoke("boat_set_size", { size }, LOCAL).catch(() => refreshBoatSizes());
}

function subscribe(listener: () => void): () => void {
  if (!started) {
    started = true;
    void refreshBoatAccount();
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
/// for its project, on GitHub, with This Mac connected to Boat.
export function onBoat(projects: Project[], path: string | null): boolean {
  const project = path ? projects.find((p) => p.path === path) : undefined;
  return !!project && !!githubSlug(project.remote) && account.connected && boatPicked(projectKey(project));
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export const boatIo: PlaceIo = {
  start: async (slug) => {
    const id = await invoke<string>("boat_start_machine", { repo: slug, size: sizes?.picked ?? null }, LOCAL).catch((e) => {
      void refreshBoatSizes();
      throw e;
    });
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
  setWeekly: (server: ServerId, repo: string, on: boolean) => invokeNewer<BoatBase>("boat_base_set_weekly", { repo, on }, server),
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
