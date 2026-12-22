import { dropBoatWarm, sameTarget, takeBoatWarm, warmBoat, type BoatTarget } from "@/lib/boatWarm";
import type { Placed, PlaceStep } from "@/lib/cloud";
import { invoke } from "@/lib/transport";
import type { ApprovalPolicy, Effort, Harness, ModelId } from "@/types/events";

/// What the next new thread would start on, as `prewarm_session` takes it.
export type PrewarmPicks = {
  harness: Harness;
  model: ModelId;
  effort: Effort | null;
  permissionMode: ApprovalPolicy;
  fast: boolean;
  cwd: string;
  /// Set where the task gets a Boat machine of its own: the machine is what
  /// warms, and the agent then warms on it.
  boat?: BoatTarget | null;
  /// The task gets a worktree, so nothing is held for it: the server only
  /// fetches the commit the tree will start from.
  worktree?: boolean;
};

/// What warming on `picks` holds, each dropped its own way.
const kind = (picks: PrewarmPicks | null) => (picks?.boat ? "machine" : picks?.worktree ? "nothing" : "agent");

/// How long a warm agent outlives the reader's last keystroke, or the end of
/// their dictation. Each costs ~200MB, so it is held only while a thread is
/// plainly being written.
export const COOL_AFTER_MS = 60_000;

/// How long a warm Boat machine does (Yogesh's call). It bills while it runs,
/// and the server's own reaper deletes one never given a task at ten minutes
/// idle, should this app go away first.
export const BOAT_COOL_AFTER_MS = 120_000;

/// How often a reader still typing, or dictating, tells the server so. Its own
/// drop comes at 90s unasked, which covers an app that went away mid-sentence.
export const REFRESH_MS = 30_000;

let picks: PrewarmPicks | null = null;
let warm: PrewarmPicks | null = null;
let askedAt = 0;
let typedAt = -Infinity;
let dictating = false;
let cool: ReturnType<typeof setTimeout> | null = null;
let beat: ReturnType<typeof setInterval> | null = null;

const same = (a: PrewarmPicks | null, b: PrewarmPicks | null) => JSON.stringify(a) === JSON.stringify(b);

const agentOf = ({ harness, model, effort, permissionMode, fast }: PrewarmPicks) => ({
  harness,
  model,
  effort,
  permissionMode,
  fast,
});

/// A server from before either command answers `unknown command`; nothing is
/// lost but the head start.
function ask(force = false) {
  if (!picks) return;
  if (picks.boat) {
    warm = picks;
    warmBoat(picks.boat, agentOf(picks));
    return;
  }
  if (!force && same(warm, picks) && Date.now() - askedAt < REFRESH_MS) return;
  warm = picks;
  askedAt = Date.now();
  void invoke("prewarm_session", picks).catch(() => {});
}

/// Lets go of what `held` warmed: its machine, or its agent here.
function release(held: PrewarmPicks) {
  if (kind(held) === "machine") dropBoatWarm();
  if (kind(held) === "agent") void invoke("drop_prewarm", { cwd: held.cwd }).catch(() => {});
}

/// Drops what is warm once its hold has run from the last keystroke or the
/// end of dictation. Counted from there, not from the call, since the hold
/// differs by kind and a pick can change the kind after the keystroke.
function coolLater() {
  if (cool) clearTimeout(cool);
  const hold = warm?.boat ? BOAT_COOL_AFTER_MS : COOL_AFTER_MS;
  cool = setTimeout(
    () => {
      cool = null;
      if (dictating || !warm) return;
      release(warm);
      warm = null;
    },
    Math.max(0, typedAt + hold - Date.now()),
  );
}

/// The picks the New task composer would send on, or `null` where it is not
/// up or cannot start warm. A change never warms by itself: only a warm agent
/// already held moves onto the new picks, so it still matches the send. Boat
/// is the exception, since its machine is the long wait: picked while the
/// reader is writing, it starts at once, as does a worktree's fetch, which
/// holds nothing. A machine for other picks, or none, is dropped.
export function setPrewarmPicks(next: PrewarmPicks | null) {
  if (same(picks, next)) return;
  picks = next;
  if (warm && next && kind(warm) !== kind(next)) {
    release(warm);
    warm = null;
  } else if (warm?.boat && !sameTarget(warm.boat, next?.boat)) {
    dropBoatWarm();
    warm = null;
  }
  const writing = dictating || Date.now() - typedAt < BOAT_COOL_AFTER_MS;
  if (picks && (warm || (kind(picks) !== "agent" && writing))) {
    ask(true);
    if (!dictating) coolLater();
  }
}

/// A keystroke in the New task composer: warms an agent, and keeps it for
/// [`COOL_AFTER_MS`] after the last one.
export function prewarmTyped() {
  typedAt = Date.now();
  if (!picks) return;
  ask();
  if (!dictating) coolLater();
}

/// Dictation starting or ending in the New task composer. Held warm all the
/// way through, the cool-down starting once it ends.
export function prewarmDictating(on: boolean) {
  if (on === dictating) return;
  dictating = on;
  if (beat) clearInterval(beat);
  beat = null;
  if (on) {
    if (!picks) return;
    if (cool) clearTimeout(cool);
    cool = null;
    ask();
    beat = setInterval(() => ask(true), REFRESH_MS);
  } else {
    typedAt = Date.now();
    if (warm) coolLater();
  }
}

/// The warm Boat machine for a send to `target`, which nothing here drops
/// from now on, or null where none is held for it. See [`takeBoatWarm`].
export function takeWarmBoat(target: BoatTarget, onStep: (step: PlaceStep) => void): Promise<Placed> | null {
  const taken = takeBoatWarm(target, onStep);
  if (taken && warm?.boat) {
    if (cool) clearTimeout(cool);
    cool = null;
    warm = null;
  }
  return taken;
}

/// Forgets everything, for tests.
export function resetPrewarm() {
  if (cool) clearTimeout(cool);
  if (beat) clearInterval(beat);
  picks = warm = null;
  cool = beat = null;
  askedAt = 0;
  typedAt = -Infinity;
  dictating = false;
}
