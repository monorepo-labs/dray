import { invoke, listen, LOCAL } from "@/lib/transport";
import { useCallback, useEffect, useRef, useState } from "react";

import type { ApprovalPolicy, Effort, Harness, ModelId } from "@/types/events";

/// A task written and saved but not started: the prompt plus the composer picks
/// it will start with. Stored whole in `~/.dray/drafts.json`, which Rust keeps
/// untyped — this is the only statement of the shape.
///
/// No branch: picking one checks it out, so restoring it would move the tree.
export type Draft = {
  id: string;
  prompt: string;
  projectPath: string;
  harness: Harness;
  model: ModelId;
  effort: Effort | null;
  permissionMode: ApprovalPolicy;
  fast: boolean;
  useWorktree: boolean;
  /// Where the worktree starts: the worktree branch picker's pick, or
  /// `dray draft new --base`'s, carried through to the send.
  base?: string | null;
  created: string;
};

/// The composer key an open draft's text lives under in `useDraft`, apart from
/// the new-task composer's `null` so opening a draft never overwrites text the
/// reader was typing there. Never a session id, which is a bare uuid.
export const draftKey = (id: string) => `draft:${id}`;

/// What a draft's row says: its first line, or a word for none.
export function draftTitle(draft: Draft): string {
  return draft.prompt.trim().split("\n")[0].trim() || "Empty draft";
}

/// How long typing settles before an open draft's text is written.
const SAVE_DELAY_MS = 400;

/// The saved drafts, and writes that keep the file in step.
///
/// The ref is the truth and `drafts` a copy for rendering. `update` is the
/// autosave path and moves the ref alone, publishing with its debounced write
/// — published per keystroke it re-rendered all of `App` while typing. It
/// compares first, so restoring a draft's own picks on open writes nothing.
///
/// Every write goes through one queue, so Rust takes them in the order they
/// were made: two invokes race for the file lock, and a save already in flight
/// could land after the delete that followed it and bring the draft back.
export function useDrafts(onError: (e: unknown) => void) {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const ref = useRef<Draft[]>([]);
  const pending = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const queue = useRef(Promise.resolve());
  const errorRef = useRef(onError);
  errorRef.current = onError;

  const publish = useCallback((next: Draft[]) => {
    ref.current = next;
    setDrafts(next);
  }, []);

  // Draft id → its writes queued and not yet landed. A read answered ahead of
  // them cannot know them, so it must not stand over the local copy.
  const writes = useRef(new Map<string, number>());

  /// Answers whether the write landed; a failure is reported here already.
  const enqueue = useCallback((command: string, args: Record<string, unknown>, id: string) => {
    writes.current.set(id, (writes.current.get(id) ?? 0) + 1);
    const done = queue.current.then(() =>
      invoke<void>(command, args).then(
        () => true,
        (e) => {
          errorRef.current(e);
          return false;
        },
      ),
    );
    // Counted down before the next queued step runs, so a read queued after
    // this write sees it landed.
    queue.current = done.then(() => {
      const left = (writes.current.get(id) ?? 1) - 1;
      if (left) writes.current.set(id, left);
      else writes.current.delete(id);
    });
    return done;
  }, []);

  const cancelPending = (id: string) => {
    clearTimeout(pending.current.get(id));
    pending.current.delete(id);
  };

  // Unsaved edits to a draft the CLI took away, kept in case a start that
  // failed puts it back.
  const parked = useRef(new Map<string, Draft>());

  /// Takes the file as the list. Read through the write queue, so a save
  /// already on its way is on disk before the read and cannot be dropped by it.
  /// A listed draft with an autosave still waiting, or a write queued behind
  /// the read, keeps its local copy, being newer than the file — a save or
  /// delete made while the read was out otherwise reverted the list until the
  /// next read. One the CLI took away goes, since the server refuses a removed
  /// id's saves; with an autosave waiting it parks, and gets it back, written,
  /// if the draft returns.
  const reload = useCallback(() => {
    const read = queue.current.then(() => invoke<Draft[]>("list_drafts"));
    queue.current = read.then(
      (loaded) => {
        const writing = (id: string) => writes.current.has(id);
        for (const id of pending.current.keys()) {
          if (loaded.some((d) => d.id === id)) continue;
          const local = ref.current.find((d) => d.id === id);
          if (local) parked.current.set(id, local);
          cancelPending(id);
        }
        const listed = loaded.flatMap((d) => {
          if (writing(d.id)) return ref.current.filter((r) => r.id === d.id);
          const back = parked.current.get(d.id);
          if (back) {
            parked.current.delete(d.id);
            void enqueue("save_draft", { draft: back }, d.id);
            return [back];
          }
          return [pending.current.has(d.id) ? (ref.current.find((r) => r.id === d.id) ?? d) : d];
        });
        publish(listed);
      },
      (e) => errorRef.current(e),
    );
  }, [publish, enqueue]);

  useEffect(() => {
    reload();
    const un = listen("drafts_changed", reload);
    // A server restarting tells nobody what changed while it was down.
    const back = listen("live_state", ({ server }) => {
      if (server === LOCAL) reload();
    });
    return () => {
      void un.then((off) => off());
      void back.then((off) => off());
    };
  }, [reload]);

  /// Listed only once it is on disk, and answers whether it got there: the
  /// caller clears the composer on that answer, so a failed write leaves the
  /// text where the reader typed it.
  const save = useCallback(
    async (draft: Draft) => {
      cancelPending(draft.id);
      if (!(await enqueue("save_draft", { draft }, draft.id))) return false;
      publish([...ref.current.filter((d) => d.id !== draft.id), draft]);
      return true;
    },
    [publish, enqueue],
  );

  const update = useCallback(
    (id: string, patch: Partial<Omit<Draft, "id" | "created">>) => {
      const current = ref.current.find((d) => d.id === id);
      if (!current) return;
      const changed = (Object.keys(patch) as (keyof typeof patch)[]).some(
        (k) => patch[k] !== current[k],
      );
      if (!changed) return;
      ref.current = ref.current.map((d) => (d.id === id ? { ...current, ...patch } : d));
      cancelPending(id);
      pending.current.set(
        id,
        setTimeout(() => {
          pending.current.delete(id);
          const draft = ref.current.find((d) => d.id === id);
          if (!draft) return;
          setDrafts(ref.current);
          enqueue("save_draft", { draft }, id);
        }, SAVE_DELAY_MS),
      );
    },
    [enqueue],
  );

  const remove = useCallback(
    (id: string) => {
      cancelPending(id);
      publish(ref.current.filter((d) => d.id !== id));
      enqueue("delete_draft", { id }, id);
    },
    [publish, enqueue],
  );

  /// The draft as it stands, ahead of the render the debounce holds back.
  const get = useCallback((id: string) => ref.current.find((d) => d.id === id), []);

  /// Removes a draft left with no text: it says nothing and would only clutter
  /// the list. Read off the saved prompt, not the composer's, which a send
  /// clears before anyone knows whether the session started.
  const discardIfEmpty = useCallback(
    (id: string) => {
      if (get(id)?.prompt.trim() === "") remove(id);
    },
    [get, remove],
  );

  return { drafts, save, update, remove, get, discardIfEmpty };
}
