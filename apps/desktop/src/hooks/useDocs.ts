import { useEffect, useSyncExternalStore } from "react";

import { invoke, listen, qualify, serverOfSession } from "@/lib/transport";
import { watchDocs } from "@/lib/servers";

import { closeFile, guardCloses, openInFiles } from "@/hooks/useOpenFiles";
import { channel } from "@/lib/channel";
import { isMarkdownPath } from "@/lib/markdown";
import type { SaveOutcome } from "@/types/events";

/// Whether the reader is reading the file or writing it. Per doc, not one
/// setting for the panel: a reader flipping one file into edit mode has said
/// nothing about the next one they open.
export type DocMode = "view" | "edit";

/// A tagged union over the read's lifecycle, so there is no state in which a
/// draft exists without the text it was made from. A `text` field plus a
/// `loaded` boolean is the same data with one extra way to be wrong.
export type DocBody =
  | { status: "loading" }
  | { status: "error"; message: string }
  | {
      status: "ready";
      /// The text this draft was made from, and what the next save compares
      /// against.
      base: string;
      draft: string;
      /// The file changed on disk under a dirty draft. A clean doc adopts the
      /// new text instead, so this is only ever set where something would be
      /// lost either way.
      stale: boolean;
      saving: boolean;
      /// Why the last write failed, where it failed for a reason other than
      /// staleness — and a re-read the reader *asked* for, which fails the same
      /// way and has the same one line of the stale strip to say so in.
      saveError: string | null;
    };

export type Doc = { path: string; mode: DocMode; body: DocBody };

/// A ready body, named so the rules below can take one without restating the
/// union member.
type Ready = Extract<DocBody, { status: "ready" }>;

/// Whether the draft has moved off what was read.
///
/// Derived on every read rather than stored beside the text, because a stored
/// flag is what lets the two disagree — an edit that forgets to set it leaves a
/// changed file the panel calls clean, and a save that forgets to clear it
/// leaves a saved one it calls dirty.
export function isDirty(doc: Doc): boolean {
  return doc.body.status === "ready" && doc.body.draft !== doc.body.base;
}

/// What a doc becomes when the file underneath it is read again.
///
/// A clean doc takes the new text outright: nothing is lost, and the reader is
/// looking at what the file says rather than at what it said. A dirty one keeps
/// its draft and is flagged instead — the two versions are both wanted, and
/// only the reader can say which. Disk text equal to `base` is no news at all,
/// so it leaves the doc exactly as it was.
///
/// `base` deliberately stays put on the stale branch. It is what the next save
/// sends as `expect`, and moving it to the disk text would turn the backend's
/// compare-and-swap into a silent overwrite of the write that caused this.
export function withDiskText(body: Ready, disk: string): Ready {
  // `stale` *means* "disk differs from base", so a file put back to what the
  // draft was made from is no longer stale — the flag has to come down as
  // readily as it went up. Left standing it is unclearable: nothing else lowers
  // it, and `saveDoc` refuses to send while it is set, so the reader is locked
  // out of saving a file nothing is wrong with.
  if (disk === body.base) return body.stale ? { ...body, stale: false } : body;
  if (body.draft === body.base) {
    return { ...body, base: disk, draft: disk, stale: false };
  }
  // The same body where nothing moves, so a repeat read is no change at all.
  return body.stale ? body : { ...body, stale: true };
}

/// Open docs, per session, in the order they were opened.
///
/// Keyed by session because a doc is opened from a transcript, and a transcript
/// belongs to one session — a chip strip held for the whole app put a file
/// opened in one session on screen in every other one, with nothing but its
/// path to say where it came from. The panel hides rather than unmounts either
/// way, so a session's own docs still survive being switched away from and
/// back.
///
/// Two sessions can therefore hold their own draft of one file. That is not a
/// silent race: `saveDoc` sends the text its draft was made from as `expect`
/// and the backend re-reads before writing, so the second save answers `stale`
/// and draws the strip rather than overwriting the first.
const bySession = new Map<string, SessionDocs>();

type SessionDocs = { docs: Doc[]; activePath: string | null };

/// Shared by every session that has opened nothing, so an untouched session
/// costs no entry and the snapshot keeps one identity across its renders.
const EMPTY: SessionDocs = { docs: [], activePath: null };

/// Every export here takes the session it acts on, and there is deliberately no
/// module-level "current session" to fall back on.
///
/// One was tried, written from `App`'s selection, and it is a race however it is
/// written: during render it publishes to a render React may abandon, and from
/// an effect it lags the commit — so a click or a `doc_changed` landing in that
/// window acts on the session just left, and where both hold the same file that
/// is the wrong draft written to disk. An argument cannot lag anything, since it
/// arrives with the render that drew the control.
///
/// The one caller not holding an id already is the transcript's file link, four
/// components deep, and it reads `useChatSession` — which is the id of the
/// transcript that drew the link, the only correct answer there anyway.

/// Bumped every time a path is opened by a click, an already-open one included.
/// What tells `App` to bring the pane forward — the count cannot, since
/// reopening an open file leaves it unchanged.
let opened = 0;

const changed = channel<void>();

/// Bumped whenever a read or a save is issued for a path, and whenever the path
/// is closed. An async answer only lands where the number it captured is still
/// current, which is what stops a slow read from writing over a newer one and
/// stops either from re-adding a doc the reader has closed.
///
/// Per path rather than one counter for the store, unlike `usePrMarks`: a
/// single number would make opening a second file discard the first file's
/// read, and one draft's edits have nothing to say about another's. Per
/// *session* as well, since two sessions holding one file hold two drafts, and
/// closing it in one must not cancel the other's read.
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

function state(sid: string): SessionDocs {
  return bySession.get(sid) ?? EMPTY;
}

/// Merges over what the session holds, so a caller moving one field cannot drop
/// another by forgetting to name it.
function write(sid: string, next: Partial<SessionDocs>) {
  bySession.set(sid, { ...state(sid), ...next });
  emit();
}

/// Drops what a deleted session held, text and all, its Files view's drafts
/// included. A read still out finds neither its entry nor its number, so it
/// lands nowhere.
export function forgetDocs(sid: string) {
  let gone = false;
  for (const store of [sid, filesDocKey(sid), libraryDocKey(sid)]) {
    if (!bySession.delete(store)) continue;
    gone = true;
    for (const key of seqByPath.keys()) if (key.startsWith(`${store}\n`)) seqByPath.delete(key);
  }
  if (gone) emit();
}

/// The key the Files view keeps a session's markdown drafts under, beside the
/// session's own. A separate entry, so a file being edited in Files draws no
/// chip in the Docs panel, and every rule here — dirtiness, the stale strip,
/// the compare-and-swap save — applies to it unchanged.
export function filesDocKey(sid: string): string {
  return `files\n${sid}`;
}

/// The key a bot's Library keeps the doc it has open under, for `filesDocKey`'s
/// reason: its own entry, every editing rule unchanged, no chip in Docs.
export function libraryDocKey(sid: string): string {
  return `library\n${sid}`;
}

/// Hands a doc the text the Files view read for it. A new one starts rendered;
/// an open one takes it by `withDiskText`'s rules, so a draft is never lost to
/// a re-read. The Files view owns reading and watching here, and this store
/// only the draft, since the two watch under different scopes.
export function syncDoc(store: string, path: string, text: string) {
  const doc = find(store, path);
  if (!doc) {
    write(store, {
      docs: [
        ...state(store).docs,
        {
          path,
          mode: "view",
          body: { status: "ready", base: text, draft: text, stale: false, saving: false, saveError: null },
        },
      ],
    });
    return;
  }
  // Mid-save the read is the save's own echo, or a write the save's
  // compare-and-swap is about to answer for; `refreshDoc` skips it the same way.
  if (doc.body.status !== "ready" || doc.body.saving) return;
  const next = withDiskText(doc.body, text);
  if (next !== doc.body) patchReady(store, path, () => next);
}

/// A Files tab whose close is waiting on the reader, it holding unsaved edits.
let closing: { sid: string; path: string; closing?: () => void } | null = null;

/// Every Files tab close comes through here first, from the cross, ⌘W and a
/// split pane alike. A dirty draft holds the close and asks; a clean one is
/// dropped with its tab. Held without a question mid-save, the Docs panel's
/// rule: the write is already with the OS, so "discard" would be a lie.
guardCloses((sid, path, then) => {
  const store = filesDocKey(sid);
  const doc = find(store, path);
  if (!doc) return false;
  if (!isDirty(doc)) {
    closeDoc(store, path);
    return false;
  }
  if (doc.body.status === "ready" && !doc.body.saving) {
    closing = { sid, path, closing: then };
    emit();
  }
  return true;
});

/// The Files tab in `sid` waiting on "Close without saving?", if one is.
export function useFileCloseQuestion(sid: string | null): string | null {
  useSyncExternalStore(changed.subscribe, getVersion, getVersion);
  return sid && closing?.sid === sid ? closing.path : null;
}

/// Settles that question: discarding drops the draft and closes the tab.
export function answerFileClose(discard: boolean) {
  const asked = closing;
  closing = null;
  emit();
  if (!asked || !discard) return;
  closeDoc(filesDocKey(asked.sid), asked.path);
  closeFile(asked.sid, asked.path, asked.closing);
}

type DocsSnapshot = SessionDocs & { opened: number };

/// Bumped on every change. `useSyncExternalStore` subscribes to *this* rather
/// than to a built snapshot object, so the view each caller reads is derived
/// from the session id it passed in — no shared "current session" for a read to
/// be wrong about.
let version = 0;

function emit() {
  version += 1;
  changed.emit();
}

function find(sid: string, path: string): Doc | undefined {
  return state(sid).docs.find((doc) => doc.path === path);
}

/// Replaces one doc in place, leaving the rest and their identities alone.
/// A no-op where the path is gone, which is what most of the async guards below
/// come down to.
function patch(sid: string, path: string, next: (doc: Doc) => Doc) {
  const { docs } = state(sid);
  const at = docs.findIndex((doc) => doc.path === path);
  if (at === -1) return;
  write(sid, { docs: docs.map((doc, i) => (i === at ? next(doc) : doc)) });
}

/// Same, for the ready case alone — every rule below is about a doc whose text
/// has already arrived.
function patchReady(sid: string, path: string, next: (body: Ready) => Ready) {
  patch(sid, path, (doc) =>
    doc.body.status === "ready" ? { ...doc, body: next(doc.body) } : doc,
  );
}

/// What a click on a path in the transcript does.
///
/// Neither kind leaves Dray any more: markdown opens in the Docs panel, which
/// renders and edits it, and everything else opens in the Files view, which
/// highlights it and takes the line the link named. A file this app can already
/// show is not one to leave the app for — and the reader who wants their own
/// editor asks for it by ⌘-clicking, which [FileLink](../components/chat/FileLink.tsx)
/// answers with `openFile` before this is ever reached.
///
/// The decision lives here rather than in [openWith](../lib/openWith.ts): that
/// module is about the apps on this machine, and having it reach into a panel's
/// store would put this rule somewhere it cannot be read from.
export function openPath(sid: string | null, raw: string, line?: number): void {
  // An agent names its own machine's paths, so a remote session's are keyed
  // on its server before either panel reads one. A folder link's trailing
  // slash is dropped, or `/x/` and `/x` open as two tabs — but read first,
  // since it says a `notes.md/` is a folder and no doc.
  const folder = /.\/+$/.test(raw);
  const path = qualify(raw.replace(/(?<=.)\/+$/, ""), serverOfSession(sid));
  if (!folder && isMarkdownPath(path)) return openDoc(sid, path);
  openInFiles(sid, path, line);
}

/// Opens a markdown file in the panel, reading it if it is not already open.
///
/// A path that is already open is only activated. It is not re-read, which
/// would be a way for a second click on a chip's own file to throw away a draft.
export function openDoc(sid: string | null, path: string): void {
  // Nothing to open a doc *into*. The panel belongs to a session, and the one
  // route here with none selected is the issues page, which draws no panel.
  if (!sid) return;

  opened += 1;
  const { docs } = state(sid);

  if (find(sid, path)) return write(sid, { activePath: path });

  write(sid, {
    docs: [...docs, { path, mode: "view", body: { status: "loading" } }],
    activePath: path,
  });

  const seq = issue(sid, path);
  invoke<string>("read_doc", { path })
    .then((text) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (doc) => ({
        ...doc,
        body: { status: "ready", base: text, draft: text, stale: false, saving: false, saveError: null },
      }));
    })
    .catch((err) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (doc) => ({ ...doc, body: { status: "error", message: String(err) } }));
    });
}

/// Brings an already-open doc forward.
export function selectDoc(sid: string | null, path: string) {
  if (!sid) return;
  if (state(sid).activePath === path) return;
  write(sid, { activePath: path });
}

/// Closes a doc, discarding whatever draft it held.
///
/// Closing the active one has to leave `activePath` naming a doc that is still
/// open, or `null` once the last one goes. A strip of chips pointing at nothing
/// is what a stale `activePath` looks like on screen.
export function closeDoc(sid: string | null, path: string) {
  if (!sid) return;
  const { docs, activePath } = state(sid);
  const at = docs.findIndex((doc) => doc.path === path);
  if (at === -1) return;
  // A read or save still out for this path must not write into the store after
  // the reader has closed it.
  issue(sid, path);
  const left = docs.filter((doc) => doc.path !== path);
  write(sid, {
    docs: left,
    activePath:
      activePath === path ? (left[at]?.path ?? left[at - 1]?.path ?? null) : activePath,
  });
}

/// Switches one doc between reading and writing.
export function setDocMode(sid: string | null, path: string, mode: DocMode) {
  if (sid) patch(sid, path, (doc) => (doc.mode === mode ? doc : { ...doc, mode }));
}

/// Takes a keystroke. The draft is the only thing that moves — dirtiness is read
/// back off it, and staleness is about the file rather than about the edit.
export function setDocDraft(sid: string | null, path: string, draft: string) {
  if (sid) patchReady(sid, path, (body) => (body.draft === draft ? body : { ...body, draft }));
}

/// Re-reads the file and takes it, discarding the draft. What the stale strip's
/// Reload offers.
export function reloadDoc(sid: string | null, path: string) {
  if (!sid) return;
  const doc = find(sid, path);
  if (doc?.body.status !== "ready" || doc.body.saving) return;

  const seq = issue(sid, path);
  invoke<string>("read_doc", { path })
    .then((text) => {
      if (!current(sid, path, seq)) return;
      patchReady(sid, path, (body) => ({
        ...body,
        base: text,
        draft: text,
        stale: false,
        saveError: null,
      }));
    })
    .catch((err) => {
      if (!current(sid, path, seq)) return;
      patchReady(sid, path, (body) => ({ ...body, saveError: String(err) }));
    });
}

/// Writes the draft, refusing to clobber a file that moved underneath it.
///
/// `expect` is the text this draft was made from, and the backend re-reads
/// before writing — so a save that would lose somebody else's write answers
/// `"stale"` and writes nothing. `force` sends `null` instead, which is the
/// reader saying they have been shown the clash and want their own version
/// anyway.
///
/// Where the watcher has already flagged the doc, nothing is sent at all: the
/// backend could only answer `Stale`, and the strip saying so is already on
/// screen. Where it has not, the compare-and-swap catches it, which is what
/// covers a file that moved between the last read and the press.
export async function saveDoc(
  sid: string | null,
  path: string,
  { force = false }: { force?: boolean } = {},
): Promise<SaveOutcome | null> {
  if (!sid) return null;
  const doc = find(sid, path);
  if (doc?.body.status !== "ready" || doc.body.saving) return null;

  if (doc.body.stale && !force) return "stale";

  // Captured now. The reader can type while the write is out, so adopting
  // whatever the draft holds when the promise resolves would mark an edit made
  // mid-save as already saved.
  const sent = doc.body.draft;
  const expect = force ? null : doc.body.base;
  const seq = issue(sid, path);

  patchReady(sid, path, (body) => ({ ...body, saving: true, saveError: null }));

  try {
    const outcome = await invoke<SaveOutcome>("save_doc", { path, text: sent, expect });
    if (!current(sid, path, seq)) return null;
    patchReady(sid, path, (body) =>
      outcome === "stale"
        ? { ...body, saving: false, stale: true }
        : { ...body, saving: false, base: sent, stale: false, saveError: null },
    );
    return outcome;
  } catch (err) {
    if (!current(sid, path, seq)) return null;
    patchReady(sid, path, (body) => ({ ...body, saving: false, saveError: String(err) }));
    return null;
  }
}

/// What ⌘S calls. A no-op where there is nothing to write, so the chord is free
/// to be pressed out of habit.
export function saveActiveDoc(sid: string | null) {
  if (!sid) return;
  const { activePath } = state(sid);
  if (!activePath) return;
  const doc = find(sid, activePath);
  if (!doc || !isDirty(doc)) return;
  void saveDoc(sid, activePath);
}

/// Re-reads the doc on screen. What ⌘R and the tab row's button call.
export function refreshActiveDoc(sid: string | null) {
  if (!sid) return;
  const path = state(sid).activePath;
  if (path) refreshDoc(sid, path);
}

/// Re-reads one open doc, per `withDiskText` — a clean one adopts the file, a
/// dirty one is flagged and keeps its draft, which is what makes this safe to
/// fire from a watcher while somebody is typing.
///
/// The guarantee is the compare-and-swap at save time, which holds whether or
/// not anything ever re-read; this is what lets a reader find out *before* they
/// press Save rather than in a dialog after it.
///
/// A doc whose first read failed is retried outright. Refresh landing on the one
/// state with a visible error and doing nothing would be a control that provably
/// cannot help.
function refreshDoc(sid: string | null, path: string) {
  if (!sid) return;
  const doc = find(sid, path);
  if (!doc || doc.body.status === "loading") return;
  if (doc.body.status === "ready" && doc.body.saving) return;

  const seq = issue(sid, path);
  invoke<string>("read_doc", { path })
    .then((text) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (it) =>
        it.body.status === "ready"
          ? { ...it, body: withDiskText(it.body, text) }
          : {
              ...it,
              body: {
                status: "ready",
                base: text,
                draft: text,
                stale: false,
                saving: false,
                saveError: null,
              },
            },
      );
    })
    .catch((err) => {
      if (!current(sid, path, seq)) return;
      patch(sid, path, (it) =>
        it.body.status === "ready"
          ? { ...it, body: { ...it.body, saveError: String(err) } }
          : { ...it, body: { status: "error", message: String(err) } },
      );
    });
}

/// One session's view of the store. Exported so the split between sessions can
/// be tested without a renderer.
export function docsFor(sid: string | null): DocsSnapshot {
  return { ...(sid ? state(sid) : EMPTY), opened };
}

/// A session's open docs, and which one its panel is showing.
///
/// The subscription is to the version counter and the view is derived here, so
/// two callers holding different sessions each read their own — where a single
/// stored snapshot could only ever describe one of them.
export function useDocs(sid: string | null): DocsSnapshot {
  useSyncExternalStore(changed.subscribe, getVersion, getVersion);
  return docsFor(sid);
}

function getVersion() {
  return version;
}

/// Every `watch_docs` call, in the order it was made.
///
/// The command replaces the whole watch set, so the last one to *arrive* is the
/// one that stands — and two `invoke`s can land in either order. Arm, disarm and
/// re-arm all go through here, so a stop cannot overtake the arming beside it
/// and a stale set cannot win. StrictMode's mount/unmount/mount is the ordinary
/// case, not a corner one.
///
/// A chain rather than a generation number checked in Rust: it is three lines on
/// the side that already knows the order, and nothing has to be added to the
/// wire for the backend to re-derive it. A failed call is swallowed so one
/// cannot break the chain for the rest of the run — watching is best effort, and
/// the panel keeps its Refresh button either way.
let watching: Promise<unknown> = Promise.resolve();

function watch(paths: string[]): Promise<unknown> {
  watching = watching
    // Scoped, since the Files view holds its own open set: one watcher for both
    // would mean whichever panel opened last silently took the other's watch
    // away.
    .then(() => watchDocs("docs", paths))
    .catch(() => {});
  return watching;
}

/// Keeps the open docs current with the files underneath them.
///
/// The watch set is re-armed whenever the open set changes — which a session
/// switch is, so a session's docs stop being watched the moment its panel is off
/// screen. An event landing after that finds nothing to patch and costs a
/// no-op.
///
/// A clean doc adopts the new text silently, which is the whole point: an agent
/// rewriting the file the reader is looking at should move the text on screen.
/// A dirty one is flagged instead and keeps every keystroke, which is what puts
/// the strip up over it with Discard and Overwrite to choose between.
export function useDocWatcher(sid: string | null) {
  const { docs } = useDocs(sid);
  // A joined key rather than the array itself, so a render that rebuilds the
  // list without changing the set does not re-arm the watcher. Only ever a
  // dependency — the paths sent are read off `docs`, never split back out of
  // this, since a newline is legal in a path.
  const key = docs.map((doc) => doc.path).join("\n");

  useEffect(() => {
    void watch(docsFor(sid).docs.map((doc) => doc.path));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, sid]);

  // The panel unmounts when no session is selected, and a watcher left armed
  // there emits into nothing for the rest of the run.
  useEffect(() => () => void watch([]), []);

  // Re-registered per session rather than held with `[]` deps and a ref: the
  // watch set is this session's files, so an event arriving under a listener
  // still closed over the last one would re-read a path that session may not
  // even have open.
  useEffect(() => {
    const un = listen<string>("doc_changed", (event) => refreshDoc(sid, event.payload));
    return () => void un.then((off) => off());
  }, [sid]);
}
