import { useEffect, useSyncExternalStore } from "react";

import { invoke, listen } from "@/lib/transport";
import { watchDocs } from "@/lib/servers";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { pushClosedTab } from "@/lib/tabOrder";
import type { FileBody } from "@/types/events";

/// A tagged union over the read, so there is no state in which a body exists
/// beside an error explaining why it doesn't.
export type FileState =
  | { status: "loading" }
  | { status: "error"; message: string }
  | { status: "ready"; body: FileBody };

export type OpenFile = {
  /// Absolute. The tree opens files under the session's directory, and a chat
  /// link can open one from anywhere.
  path: string;
  /// The line a link named, where it named one. The viewer scrolls to it and
  /// marks it; nothing else reads it.
  line?: number;
  /// Bumped every time this path is opened afresh. What the viewer scrolls
  /// on — `line` alone cannot, since clicking the same link twice asks to be
  /// taken back to a line it is already sitting on.
  reveal: number;
  state: FileState;
};

/// Whether a tab holds a folder's listing, for its icon. Unknown until read.
export function isFolder(file: OpenFile): boolean {
  return file.state.status === "ready" && file.state.body.kind === "dir";
}

type SessionFiles = { open: OpenFile[]; active: string | null };

/// Open files, per session, in the order they were opened.
///
/// Keyed by session for [useDocs](./useDocs.ts)'s reason: a file is opened from
/// one transcript or one session's tree, and a strip held for the whole app put
/// a tab opened in one session on screen in every other one. The view hides
/// rather than unmounts, so a session's own tabs survive being switched away
/// from and back either way.
///
/// The paths and the active one are kept in local storage, so a quit — an
/// update's relaunch included — reopens on the same tabs. Their text is read
/// again when the session's view first mounts (`useOpenFilesWatcher`).
const bySession = new Map<string, SessionFiles>();

const STORE_KEY = "ade.openFiles";

type Saved = Record<string, { paths: string[]; active: string | null }>;

for (const [sid, saved] of Object.entries(readLocalStorage<Saved>(STORE_KEY, {}))) {
  if (!Array.isArray(saved?.paths) || saved.paths.length === 0) continue;
  bySession.set(sid, {
    open: saved.paths.map((path) => ({ path, reveal: 0, state: { status: "loading" } })),
    active: saved.paths.includes(saved.active ?? "") ? saved.active : saved.paths[0],
  });
}

let lastSaved = "";

/// Written only where the set, order or active file moved: a read landing
/// patches the store too, and every open file reads on each turn's end.
function persist() {
  const saved: Saved = {};
  for (const [sid, { open, active }] of bySession) {
    // A bot row's pick tab is in memory, so the files opened in it are too.
    if (sid.startsWith("pick:")) continue;
    if (open.length > 0) saved[sid] = { paths: open.map((file) => file.path), active };
  }
  const json = JSON.stringify(saved);
  if (json === lastSaved) return;
  lastSaved = json;
  writeLocalStorage(STORE_KEY, saved);
}

/// Shared by every session that has opened nothing, so an untouched session
/// costs no entry and keeps one snapshot identity across its renders.
const EMPTY: SessionFiles = { open: [], active: null };

/// Bumped every time a path is opened by a click, an already-open one included.
/// What tells `App` to bring the view forward — the count cannot, since
/// reopening an open file leaves it unchanged.
let opened = 0;

/// Bumped on every change. `useSyncExternalStore` subscribes to *this* rather
/// than to a built snapshot, so each caller's view is derived from the session
/// id it passed in.
let version = 0;

const changed = channel<void>();

function emit() {
  version += 1;
  changed.emit();
}

/// Bumped whenever a read is issued for a path, and whenever the path is
/// closed. An async answer only lands where the number it captured is still
/// current, which stops a slow read writing over a newer one and stops it
/// re-adding a tab the reader has closed. Per path *and* per session, since two
/// sessions holding one file hold two reads.
const seqByPath = new Map<string, number>();

function issue(sid: string, path: string): number {
  const key = `${sid}\n${path}`;
  const next = (seqByPath.get(key) ?? 0) + 1;
  seqByPath.set(key, next);
  return next;
}

function current(sid: string, path: string, seq: number): boolean {
  return seqByPath.get(`${sid}\n${path}`) === seq;
}

function state(sid: string): SessionFiles {
  return bySession.get(sid) ?? EMPTY;
}

function write(sid: string, next: Partial<SessionFiles>) {
  bySession.set(sid, { ...state(sid), ...next });
  persist();
  emit();
}

/// Drops every store whose key starts with `prefix`: a closed pick tab's, one
/// per target it was on.
export function forgetOpenFilesUnder(prefix: string) {
  for (const sid of [...bySession.keys()]) if (sid.startsWith(prefix)) forgetOpenFiles(sid);
}

/// Drops what a deleted session held, text and all. A read still out finds
/// neither its entry nor its number, so it lands nowhere.
export function forgetOpenFiles(sid: string) {
  if (!bySession.delete(sid)) return;
  for (const key of seqByPath.keys()) if (key.startsWith(`${sid}\n`)) seqByPath.delete(key);
  persist();
  emit();
}

/// Replaces one file in place, leaving the rest and their identities alone. A
/// no-op where the path is gone, which is what the async guards come down to.
function patch(sid: string, path: string, next: (file: OpenFile) => OpenFile) {
  const { open } = state(sid);
  const at = open.findIndex((file) => file.path === path);
  if (at === -1) return;
  write(sid, { open: open.map((file, i) => (i === at ? next(file) : file)) });
}

/// Opens a file in the Files view, reading it if it is not already open.
///
/// An already-open path is activated and revealed rather than re-read: its text
/// is on screen and the file underneath is watched, so a second click is a
/// request to *look* at it, not to fetch it again. `bring` false leaves
/// `opened` alone, for a view already on screen that is not the session's own.
export function openInFiles(sid: string | null, path: string, line?: number, bring = true): void {
  // Nothing to open a file *into*. The view belongs to a session, and the one
  // route here with none selected is the issues page, which draws no view.
  if (!sid) return;

  if (bring) opened += 1;
  const { open } = state(sid);

  if (open.some((file) => file.path === path)) {
    patch(sid, path, (file) => ({ ...file, line, reveal: file.reveal + 1 }));
    return write(sid, { active: path });
  }

  write(sid, {
    open: [...open, { path, line, reveal: 0, state: { status: "loading" } }],
    active: path,
  });
  read(sid, path);
}

/// Puts a closed file back without bringing it forward: ⌘⇧T restores a tab,
/// it does not switch to one. Leaves `opened` alone, which is what moves the
/// view.
export function reopenFile(sid: string, path: string) {
  const { open, active } = state(sid);
  if (open.some((file) => file.path === path)) return;
  write(sid, {
    open: [...open, { path, reveal: 0, state: { status: "loading" } }],
    active: active ?? path,
  });
  read(sid, path);
}

/// Brings an already-open file forward.
export function activateFile(sid: string | null, path: string) {
  if (!sid) return;
  if (state(sid).active === path) return;
  write(sid, { active: path });
}

/// Asked before any tab closes; `true` holds the close, the guard having put a
/// question to the reader instead. [useDocs](./useDocs.ts) sets it, for a
/// markdown file with unsaved edits — registered rather than imported, since
/// that module already imports this one.
type CloseGuard = (sid: string, path: string, closing?: () => void) => boolean;
let closeGuard: CloseGuard | null = null;

export function guardCloses(guard: CloseGuard) {
  closeGuard = guard;
}

/// Closes a tab.
///
/// Closing the active one activates its left-hand neighbour, or the right-hand
/// one at the start — VS Code's rule, and the one that keeps `active` naming a
/// tab that is still open.
///
/// `closing` runs once nothing holds the close, before the tab goes.
export function closeFile(sid: string | null, path: string, closing?: () => void) {
  if (!sid) return;
  if (!state(sid).open.some((file) => file.path === path)) return;
  if (closeGuard?.(sid, path, closing)) return;
  closing?.();
  const { open, active } = state(sid);
  const at = open.findIndex((file) => file.path === path);
  pushClosedTab(sid, { key: `file:${path}` });
  // A read still out for this path must not write into the store after the
  // reader has closed it.
  issue(sid, path);
  const left = open.filter((file) => file.path !== path);
  write(sid, {
    open: left,
    active: active === path ? (left[at - 1]?.path ?? left[at]?.path ?? null) : active,
  });
}

/// Re-reads one open file, keeping it on screen until the new text lands.
///
/// Nothing is compared and nothing can be lost: this view never edits, so the
/// file on disk is always the right answer and adopting it silently is the
/// whole point — an agent rewriting what the reader is looking at should move
/// the text under them.
function read(sid: string, path: string) {
  const seq = issue(sid, path);
  invoke<FileBody>("read_file", { path })
    .then((body) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (file) => ({ ...file, state: { status: "ready", body } }));
    })
    .catch((err) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (file) => ({
        ...file,
        state: { status: "error", message: String(err) },
      }));
    });
}

/// Re-reads every open file. What the turn ending and the header's refresh
/// call — the agent's writes are why this view needs either.
export function refreshOpenFiles(sid: string | null) {
  if (!sid) return;
  for (const file of state(sid).open) read(sid, file.path);
}

function getVersion() {
  return version;
}

type FilesSnapshot = SessionFiles & { opened: number };

/// One session's view of the store. Exported so the split between sessions can
/// be read without a renderer.
export function openFilesFor(sid: string | null): FilesSnapshot {
  return { ...(sid ? state(sid) : EMPTY), opened };
}

/// A session's open files, and which one its viewer is showing.
export function useOpenFiles(sid: string | null): FilesSnapshot {
  useSyncExternalStore(changed.subscribe, getVersion, getVersion);
  return openFilesFor(sid);
}

/// Which watcher a view owns. The Docs panel holds `"docs"`, this view
/// `"files"` and a bot row's Files pick `"pick"`: one watcher shared would
/// mean whichever opened last silently took the other's watch away — and the
/// Files view stays mounted beside a pick.
export type FilesScope = "files" | "pick" | `pick:${string}` | `filepane:${string}`;

/// Every `watch_docs` call for this scope, in the order it was made — the same
/// chain [useDocWatcher](./useDocs.ts) keeps, and for the same reason: the
/// command replaces the whole set for a scope, and two `invoke`s can land in
/// either order. A failed call is swallowed so one cannot break the chain for
/// the rest of the run.
const watching = new Map<FilesScope, Promise<unknown>>();

function watch(scope: FilesScope, paths: string[]): Promise<unknown> {
  const next = (watching.get(scope) ?? Promise.resolve())
    .then(() => watchDocs(scope, paths))
    .catch(() => {});
  watching.set(scope, next);
  return next;
}

/// Keeps the open files current with the files underneath them.
///
/// `only` narrows it to one of the session's files, for a split file's pane:
/// watching the whole list there re-read every file once per pane.
export function useOpenFilesWatcher(sid: string | null, scope: FilesScope = "files", only?: string) {
  const { open } = useOpenFiles(sid);
  // A joined key rather than the array, so a render that rebuilds the list
  // without changing the set does not re-arm the watcher. Only ever a
  // dependency — the paths sent are read off the store, never split back out of
  // this, since a newline is legal in a path.
  const key = open.filter((file) => !only || file.path === only).map((file) => file.path).join("\n");

  useEffect(() => {
    // A tab put back from the last run has had no read issued yet.
    if (sid) {
      for (const file of state(sid).open) {
        if (only && file.path !== only) continue;
        if (!seqByPath.has(`${sid}\n${file.path}`)) read(sid, file.path);
      }
    }
    void watch(scope, openFilesFor(sid).open.map((file) => file.path).filter((p) => !only || p === only));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, sid, scope]);

  // The view unmounts when no session is selected, and a watcher left armed
  // there emits into nothing for the rest of the run.
  useEffect(() => () => void watch(scope, []), [scope]);

  // Re-registered per session rather than held with `[]` deps and a ref: the
  // watch set is this session's files, so an event arriving under a listener
  // still closed over the last one would re-read a path that session may not
  // even have open.
  useEffect(() => {
    const un = listen<string>("doc_changed", (event) => {
      if (!sid || (only && event.payload !== only)) return;
      if (state(sid).open.some((file) => file.path === event.payload)) {
        read(sid, event.payload);
      }
    });
    return () => void un.then((off) => off());
  }, [sid, only]);
}
