import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import { invoke } from "@/lib/transport";

import type { WorkStatus } from "@/types/events";

/// Last answer per directory, kept across mounts so switching sessions and
/// coming back draws the row immediately rather than blank and refilling. Not
/// invalidated by anything: every write below is a whole fresh answer, and the
/// key is the directory the answer is about.
const cache = new Map<string, WorkStatus>();

/// What is left to do with this session's work — see [handoffActions].
///
/// Read on the **falling edge of a turn**, on arriving at a session, and on
/// `refresh` — which `App` calls when Claude Code says the agent committed or
/// pushed mid-turn. Every action the row draws is a prompt now, so a turn is
/// the only thing that moves any of this from inside the app, and nothing
/// between turns moves the tree except the reader in another window. Polling
/// for that
/// would be several `git` spawns a second to catch something rare — the row
/// going one turn stale is the trade, and the same one every other read in
/// this app makes.
///
/// `session` is what makes arriving count where two sessions share a checkout
/// (a task machine's tasks, #1927): the directory alone would not change.
export function useWorkStatus(cwd: string, busy: boolean, session?: string) {
  // Read off the cache in the render that arrives. An effect copying it into
  // state redrew the whole window twice more per session opened.
  const [failed, setFailed] = useState<string | null>(null);
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const status = failed === cwd ? null : (cache.get(cwd) ?? null);
  const drawn = useRef(status);
  drawn.current = status;

  // Guards a read that outlives the session it started in, so a slow answer
  // can't write one checkout's state under another's name.
  const issued = useRef(0);

  const read = useRef((at: string) => {
    // Bumped even with nothing to read, so an answer still out for the last
    // directory cannot land on a session that has none (a bot's chat).
    const token = ++issued.current;
    if (!at) return;
    void invoke<WorkStatus>("work_status", { cwd: at })
      .then((next) => {
        // The same answer keeps its object, so it redraws nothing.
        const held = cache.get(at);
        if (!held || JSON.stringify(held) !== JSON.stringify(next)) cache.set(at, next);
        if (issued.current !== token) return;
        setFailed(null);
        if (drawn.current !== cache.get(at)) redraw();
      })
      // Infallible on the Rust side, so anything landing here is the bridge
      // itself. The row draws nothing and that is the honest answer.
      .catch(() => issued.current === token && setFailed(at));
  }).current;

  // Read on the way in even with the cached answer drawn: that is what the
  // reader saw last time, and the fresh one is what is true now.
  useEffect(() => read(cwd), [cwd, session, read]);

  // The falling edge alone: a turn *starting* changes nothing yet, and reading
  // on every render of a running turn would spawn `git` through the whole of it.
  const wasBusy = useRef(busy);
  useEffect(() => {
    const fell = wasBusy.current && !busy;
    wasBusy.current = busy;
    if (fell) read(cwd);
  }, [busy, cwd, read]);

  const refresh = useCallback(() => read(cwd), [cwd, read]);

  return { status, refresh };
}
