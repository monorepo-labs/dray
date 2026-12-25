import { useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { projectKey } from "@/lib/projectGroups";
import { cloudServer, subscribeServers } from "@/lib/servers";
import { invoke, listen, LOCAL, serverOfPath, type ServerId } from "@/lib/transport";
import type { CloudInfo, Project } from "@/types/events";

/// Dray Cloud (#857): hosted machines, each a server marked `cloud`, one per
/// task. A new task on Cloud starts its own and clones its repo there.

let info: CloudInfo = { on: false, listed: false, error: null };
let started = false;
const changed = channel<void>();

function start() {
  if (started) return;
  started = true;
  let heard = false;
  void listen<CloudInfo>("cloud_changed", ({ payload, server }) => {
    if (server !== LOCAL) return;
    heard = true;
    info = payload;
    changed.emit();
  }).then(() =>
    invoke<CloudInfo>("cloud_info", {}, LOCAL)
      .then((now) => {
        if (heard) return;
        info = now;
        changed.emit();
      })
      .catch(() => {}),
  );
}

function subscribe(listener: () => void): () => void {
  start();
  const off = changed.subscribe(listener);
  const offServers = subscribeServers(listener);
  return () => {
    off();
    offServers();
  };
}

export function useCloud(): CloudInfo {
  return useSyncExternalStore(subscribe, () => info);
}

/// Signed in: the only state in which Cloud is offered as a place to run.
export const cloudReady = (cloud: CloudInfo = info): boolean => cloud.on;

export { cloudServer as isCloud } from "@/lib/servers";

/// The `owner/repo` a project's remote names on GitHub, which is what a cloud
/// machine clones. Any other remote has nothing to clone from there.
export function githubSlug(remote: string | null | undefined): string | null {
  return remote?.match(/^(?:www\.|ssh\.)?github\.com\/([^/]+\/[^/]+)$/)?.[1] ?? null;
}

/// Which projects send new tasks to Cloud, by project key: the composer's
/// machine picker, kept apart from the checkout pick since Cloud is no one
/// checkout until a task is placed.
const PICKS = "dray.cloudPicks";
let picks: string[] = readLocalStorage<string[]>(PICKS, []);

export function cloudPicked(key: string): boolean {
  return picks.includes(key);
}

/// Its own hook: a pick changes nothing `useCloud` returns.
export function useCloudPicks(): string[] {
  return useSyncExternalStore(subscribe, () => picks);
}

export function setCloudPick(key: string, on: boolean) {
  if (cloudPicked(key) === on) return;
  picks = on ? [...picks, key] : picks.filter((k) => k !== key);
  writeLocalStorage(PICKS, picks);
  changed.emit();
}

/// Whether the reader's account may run `slug` on Cloud: one org claims it and
/// that org is on a plan. Set by `cloudAccount.ts`, which reads the account;
/// a hook rather than an import, since that module imports this one.
let accountAllows: (slug: string) => boolean = () => false;
/// The org that pays for `slug`'s machines, where the account names one.
let accountOrg: (slug: string) => string | null = () => null;
/// The size ids that org may start, or null before the account is read.
let accountSizes: (slug: string) => string[] | null = () => null;

export function setCloudAllowed(
  allows: (slug: string) => boolean,
  org: (slug: string) => string | null = () => null,
  sizes: (slug: string) => string[] | null = () => null,
) {
  accountAllows = allows;
  accountOrg = org;
  accountSizes = sizes;
  changed.emit();
}

/// A machine size's id, read off its spec (`4cpu-8gb`) as the site's
/// `lib/plans.ts` mints them.
export type CloudSize = string;
export const DEFAULT_SIZE: CloudSize = "4cpu-8gb";

/// New bot's Cloud pick: no server yet, since the bot's machine is made on Create.
export const CLOUD_BOT = "cloud:";

/// Cloud for tasks is on hold (#1862): the composer offers no Cloud and no
/// task starts there. Cloud runs bots alone.
export const CLOUD_TASKS = false;
const SIZE_ID = /^\d+cpu-\d+gb$/;

/// The size the last new task was given on Cloud, which the next one starts on.
const SIZE = "dray.cloudSize";
const saved = readLocalStorage<CloudSize>(SIZE, DEFAULT_SIZE);
// A pick from before sizes were named by spec reads as the default.
let size: CloudSize = SIZE_ID.test(saved) ? saved : DEFAULT_SIZE;

export function useCloudSize(): CloudSize {
  return useSyncExternalStore(subscribe, () => size);
}

export function setCloudSize(next: CloudSize) {
  if (size === next) return;
  size = next;
  writeLocalStorage(SIZE, size);
  changed.emit();
}

/// The size a task in `slug` starts on: the last pick where its org may start
/// it, else the default.
export function cloudSizeFor(slug: string, picked: CloudSize = size): CloudSize {
  const allowed = accountSizes(slug);
  return !allowed || allowed.includes(picked) ? picked : DEFAULT_SIZE;
}

export const cloudAllowed = (slug: string) => accountAllows(slug);

/// Whether a new task in `path` goes to a fresh cloud machine: Cloud picked
/// for its project and open to the repo's org, or `path` itself a checkout on
/// one, which reusing would hand one task's machine to another.
export function onCloud(projects: Project[], path: string | null): boolean {
  if (!CLOUD_TASKS) return false;
  const project = path ? projects.find((p) => p.path === path) : undefined;
  const slug = githubSlug(project?.remote);
  if (!project || !slug) return false;
  if (cloudPicked(projectKey(project)) && accountAllows(slug)) return true;
  return cloudReady() && cloudServer(serverOfPath(project.path));
}

export type PlaceStep = "starting" | "cloning";

/// What placement reaches, apart so a test can stand in for the machine.
export type PlaceIo = {
  /// `slug` is the repo, `owner/name`, the machine gets GitHub tokens for.
  start: (slug: string) => Promise<ServerId>;
  clone: (server: ServerId, slug: string) => Promise<Project[]>;
  drop: (server: ServerId) => Promise<void>;
};

export type Placed = {
  server: ServerId;
  path: string;
  /// The machine's project list after the clone, to merge into the sidebar's.
  cloned: Project[];
};

/// A cloud step that failed, worded for the reader: what the task shows, with
/// Retry beside it, in place of a send error.
export class CloudError extends Error {}

const reason = (e: unknown) => (e instanceof Error ? e.message : String(e));

/// Starts a machine of its own for a new task in the project whose remote is
/// `remote`, and clones the repo there. A machine whose clone failed is
/// deleted, so a retry starts clean and nothing is left running for nothing.
/// `noun` names the machine in a failure: Cloud's, or the reader's own Boat.
/// `warm` is a placement already started for this task, taken where it lands
/// and placed afresh where it failed.
export async function placeTask(
  remote: string,
  io: PlaceIo,
  onStep: (step: PlaceStep) => void = () => {},
  noun = "cloud machine",
  warm: Promise<Placed> | null = null,
): Promise<Placed> {
  const slug = githubSlug(remote);
  if (!slug) throw new CloudError(`A ${noun} runs projects with a GitHub remote.`);
  if (warm) {
    try {
      return await warm;
    } catch (e) {
      console.warn(`a warm ${noun} failed, starting another`, e);
    }
  }
  onStep("starting");
  let server: ServerId;
  try {
    server = await io.start(slug);
  } catch (e) {
    throw new CloudError(`Couldn't start the ${noun}: ${reason(e)}`);
  }
  onStep("cloning");
  try {
    const cloned = await io.clone(server, slug);
    const project =
      cloned.find((p) => p.remote === remote) ??
      cloned.find((p) => p.path.endsWith(`/${slug.split("/")[1]}`));
    if (!project) throw new Error("the machine didn't list it afterwards");
    return { server, path: project.path, cloned };
  } catch (e) {
    void io.drop(server).catch(() => {});
    throw new CloudError(`Couldn't clone ${slug} onto its ${noun}: ${reason(e)}`);
  }
}

export const cloudIo: PlaceIo = {
  start: (slug) => invoke<string>("start_cloud_machine", { repo: slug, org: accountOrg(slug), size: cloudSizeFor(slug) }, LOCAL),
  clone: (server, slug) => invoke<Project[]>("clone_github_repo", { slug }, server),
  drop: (server) => invoke<void>("drop_cloud_machine", { id: server }, LOCAL),
};

/// Where a placement is, for the composer's notice. `null` while none runs.
let placing: PlaceStep | null = null;

export function setPlacing(step: PlaceStep | null) {
  placing = step;
  changed.emit();
}

export function usePlacing(): PlaceStep | null {
  return useSyncExternalStore(subscribe, () => placing);
}

/// The last cloud step that failed, and for which task: `null` for a new one.
export type CloudFailure = { sessionId: string | null; message: string };
let failure: CloudFailure | null = null;

export function setCloudFailure(next: CloudFailure | null) {
  if (failure === next) return;
  failure = next;
  changed.emit();
}

export function useCloudFailure(): CloudFailure | null {
  return useSyncExternalStore(subscribe, () => failure);
}
