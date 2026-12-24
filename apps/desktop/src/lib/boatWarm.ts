import { sandboxIo, sandboxLabel, type SandboxId } from "@/lib/byoBoat";
import { placeTask, type Placed, type PlaceIo, type PlaceStep } from "@/lib/cloud";
import { serverOlderThan, SINCE } from "@/lib/serverUpdate";
import { invoke, type ServerId } from "@/lib/transport";
import type { ApprovalPolicy, Effort, Harness, ModelId } from "@/types/events";

/// A sandbox machine started for a task the reader is still writing, so the send
/// finds it up and cloned with an agent waiting on it. One at a time: the
/// composer starts it on a keystroke or dictation (`prewarm.ts`), the send
/// takes it (`takeBoatWarm`), and anything else drops it.

/// Which machine: what `boat_start_machine` would be asked for.
export type BoatTarget = {
  /// The project here, and its remote the machine clones.
  cwd: string;
  remote: string;
  size: string | null;
  /// The server holding the key, which makes the machine.
  key: ServerId;
  /// The sandbox account the machine is on.
  provider: SandboxId;
};

/// What the agent on it starts on, as `prewarm_session` takes it.
export type BoatAgent = {
  harness: Harness;
  model: ModelId;
  effort: Effort | null;
  permissionMode: ApprovalPolicy;
  fast: boolean;
};

/// How often the agent on a held machine is asked for again. Its server drops
/// a spare 90s unasked, and a machine is held up to two minutes past the last
/// keystroke.
const AGENT_REFRESH_MS = 30_000;

type Held = {
  target: BoatTarget;
  placed: Promise<Placed>;
  done: Placed | null;
  step: PlaceStep;
  onStep: (step: PlaceStep) => void;
  dropped: boolean;
  agent: BoatAgent | null;
  asked: string | null;
  beat: ReturnType<typeof setInterval> | null;
};

let held: Held | null = null;
/// Placement's calls, where a test swapped them in; else the target's provider's.
let override: PlaceIo | null = null;
const ioFor = (target: BoatTarget): PlaceIo => override ?? sandboxIo(target.provider);

export const sameTarget = (a: BoatTarget | null | undefined, b: BoatTarget | null | undefined) =>
  !!a && !!b && a.cwd === b.cwd && a.remote === b.remote && a.size === b.size && a.key === b.key && a.provider === b.provider;

/// Asks the machine for a warm agent on the reader's picks. Not a server from
/// before in-place spares, which would park one no task there can take.
function askAgent(h: Held, force = false) {
  if (!h.done || !h.agent || h.dropped || serverOlderThan(h.done.server, SINCE.boatWarm)) return;
  const asked = JSON.stringify(h.agent);
  if (!force && asked === h.asked) return;
  h.asked = asked;
  void invoke("prewarm_session", { ...h.agent, cwd: h.done.path, worktree: true }, h.done.server).catch(() => {});
}

/// Has a machine for `target` started, or kept, with `agent` warm on it once
/// it is up. A machine for another target is dropped first.
export function warmBoat(target: BoatTarget, agent: BoatAgent) {
  if (held && !sameTarget(held.target, target)) dropBoatWarm();
  if (!held) {
    const h: Held = {
      target,
      done: null,
      step: "starting",
      onStep: () => {},
      dropped: false,
      agent: null,
      asked: null,
      beat: null,
      placed: Promise.resolve(null as never),
    };
    h.placed = placeTask(
      target.remote,
      ioFor(target),
      (step) => {
        h.step = step;
        h.onStep(step);
      },
      `${sandboxLabel(target.provider)} machine`,
    );
    h.placed.then(
      (placed) => {
        h.done = placed;
        if (h.dropped) return void ioFor(h.target).drop(placed.server).catch(() => {});
        if (held !== h) return;
        askAgent(h, true);
        h.beat = setInterval(() => {
          askAgent(h, true);
          // One with no task yet is deleted once it reads ten minutes idle.
          void invoke("note_woken", { brief: false }, placed.server).catch(() => {});
        }, AGENT_REFRESH_MS);
      },
      () => {
        if (held === h) held = null;
      },
    );
    held = h;
  }
  held.agent = agent;
  askAgent(held);
}

function release(h: Held) {
  if (h.beat) clearInterval(h.beat);
  h.beat = null;
}

/// Deletes the held machine, or the one still starting once it is up.
export function dropBoatWarm() {
  const h = held;
  if (!h) return;
  held = null;
  release(h);
  h.dropped = true;
  if (h.done) void ioFor(h.target).drop(h.done.server).catch(() => {});
}

/// The held machine's placement for a send to `target`, its steps from here
/// reported to `onStep`, or null where none is held for it.
export function takeBoatWarm(target: BoatTarget, onStep: (step: PlaceStep) => void): Promise<Placed> | null {
  const h = held;
  if (!h || !sameTarget(h.target, target)) return null;
  held = null;
  release(h);
  h.onStep = onStep;
  if (!h.done) onStep(h.step);
  return h.placed;
}

/// Whether a machine is held, for tests.
export const boatWarmHeld = () => held?.target ?? null;

/// Forgets the held machine without dropping it and swaps placement's calls,
/// for tests.
export function resetBoatWarm(next: PlaceIo | null = null) {
  if (held) release(held);
  held = null;
  override = next;
}
