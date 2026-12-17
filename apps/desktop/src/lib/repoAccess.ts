// Whether a machine's own `gh` reaches a repo, asked before the composer sends
// a task there that would clone it.

import { useEffect, useSyncExternalStore } from "react";

import { attachRemote } from "@/lib/attachPick";
import { channel } from "@/lib/channel";
import { githubSlug } from "@/lib/cloud";
import { invoke, type ServerId } from "@/lib/transport";
import type { RepoAccess } from "@/types/events";

/// The `owner/name` an attach pick clones.
export const attachSlug = (path: string | null | undefined): string | null => githubSlug(attachRemote(path));

/// A sign-in on that machine moves the answer, and nothing tells the app, so
/// an answer is asked again after this.
const FRESH_MS = 30_000;

type Entry = { at: number; value: RepoAccess | null; asking: Promise<RepoAccess> | null };
const entries = new Map<string, Entry>();
const changed = channel<void>();
const keyOf = (server: ServerId, slug: string) => `${server}\n${slug.toLowerCase()}`;

/// Asks `server` whether its `gh` reaches `slug`, sharing a read already out.
/// A server too old to say answers `unknown`, which sends and lets the clone
/// report.
export function repoAccess(server: ServerId, slug: string, force = false): Promise<RepoAccess> {
  const key = keyOf(server, slug);
  const entry = entries.get(key);
  if (entry?.asking) return entry.asking;
  if (entry?.value && !force && Date.now() - entry.at < FRESH_MS) return Promise.resolve(entry.value);
  const asking = invoke<RepoAccess>("github_repo_access", { slug }, server)
    .catch((e: unknown): RepoAccess => ({ kind: "unknown", detail: String(e) }))
    .then((value) => {
      entries.set(key, { at: Date.now(), value, asking: null });
      changed.emit();
      return value;
    });
  // An answer already on screen stays there while the next one is read.
  entries.set(key, { at: entry?.at ?? 0, value: entry?.value ?? null, asking });
  changed.emit();
  return asking;
}

const peek = (server: ServerId, slug: string): RepoAccess | null => entries.get(keyOf(server, slug))?.value ?? null;

/// What `server`'s `gh` last said about `slug`, read on mount and on every
/// change of either; `null` until the first answer lands.
export function useRepoAccess(server: ServerId | null, slug: string | null): RepoAccess | null {
  const value = useSyncExternalStore(changed.subscribe, () => (server && slug ? peek(server, slug) : null));
  useEffect(() => {
    if (server && slug) void repoAccess(server, slug);
  }, [server, slug]);
  return value;
}

/// Whether an answer means a send there cannot clone.
export const blocksClone = (access: RepoAccess | null): boolean =>
  !!access && (access.kind === "no_cli" || access.kind === "not_authenticated" || access.kind === "no_access");

/// The clone a new task's send is waiting on, drawn under the composer.
let cloning: string | null = null;
const cloningChanged = channel<void>();

export function setCloning(pick: string | null) {
  cloning = pick;
  cloningChanged.emit();
}

export const useCloning = (): string | null => useSyncExternalStore(cloningChanged.subscribe, () => cloning);
