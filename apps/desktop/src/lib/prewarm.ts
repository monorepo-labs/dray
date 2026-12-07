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
};

/// How long a warm agent outlives the reader's last keystroke, or the end of
/// their dictation. Each costs ~200MB, so it is held only while a thread is
/// plainly being written.
export const COOL_AFTER_MS = 60_000;

/// How often a reader still typing, or dictating, tells the server so. Its own
/// drop comes at 90s unasked, which covers an app that went away mid-sentence.
export const REFRESH_MS = 30_000;

let picks: PrewarmPicks | null = null;
let warm: PrewarmPicks | null = null;
let askedAt = 0;
let dictating = false;
let cool: ReturnType<typeof setTimeout> | null = null;
let beat: ReturnType<typeof setInterval> | null = null;

const same = (a: PrewarmPicks | null, b: PrewarmPicks | null) => JSON.stringify(a) === JSON.stringify(b);

/// A server from before either command answers `unknown command`; nothing is
/// lost but the head start.
function ask(force = false) {
  if (!picks) return;
  if (!force && same(warm, picks) && Date.now() - askedAt < REFRESH_MS) return;
  warm = picks;
  askedAt = Date.now();
  void invoke("prewarm_session", picks).catch(() => {});
}

function coolLater() {
  if (cool) clearTimeout(cool);
  cool = setTimeout(() => {
    cool = null;
    if (dictating || !warm) return;
    const { cwd } = warm;
    warm = null;
    void invoke("drop_prewarm", { cwd }).catch(() => {});
  }, COOL_AFTER_MS);
}

/// The picks the New task composer would send on, or `null` where it is not
/// up or cannot start warm. A change never warms by itself: only a warm agent
/// already held moves onto the new picks, so it still matches the send.
export function setPrewarmPicks(next: PrewarmPicks | null) {
  if (same(picks, next)) return;
  picks = next;
  if (warm && picks) ask(true);
}

/// A keystroke in the New task composer: warms an agent, and keeps it for
/// [`COOL_AFTER_MS`] after the last one.
export function prewarmTyped() {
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
  } else if (warm) {
    coolLater();
  }
}

/// Forgets everything, for tests.
export function resetPrewarm() {
  if (cool) clearTimeout(cool);
  if (beat) clearInterval(beat);
  picks = warm = null;
  cool = beat = null;
  askedAt = 0;
  dictating = false;
}
