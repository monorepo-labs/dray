import { type BuiltinHarness, isAcpHarness } from "@/lib/acpAgents";
import type { Harness } from "@/types/events";

export type Control = "model" | "effort" | "stance" | "fast";

/// Which composer controls each harness can apply to the prompt sent next while
/// a turn is running, measured against each CLI. The other half of `send_msg`'s
/// mid-turn gate in session.rs, stated twice because neither side can call the
/// other.
///
/// Claude Code's effort and the stance on grok and pi respawn the child, which
/// cannot happen under a running turn. Codex steers a queued prompt into the
/// running turn and ignores its model. fx refuses every change mid-prompt, but
/// its queued prompt is the next turn, so its picks wait for that turn.
/// OpenCode takes model and effort mid-prompt; its stance is permission rules
/// fixed at spawn.
const LIVE: Record<BuiltinHarness, readonly Control[]> = {
  claude_code: ["model", "stance", "fast"],
  grok: ["model", "effort", "fast"],
  pi: ["model", "effort"],
  // pi's, and its stance is `--approval-mode`, fixed at spawn.
  omp: ["model", "effort"],
  fx: ["model", "effort", "stance", "fast"],
  codex: [],
  opencode: ["model", "effort"],
  // agy takes model and thinking level mid-prompt. Its stance moves in place
  // too, but Bypass is a spawn flag, so the stance waits for the turn.
  antigravity: ["model", "effort"],
};

/// Locked while a turn runs where the harness cannot apply the control to the
/// next prompt — moved anyway, it would skip that prompt and land on the one
/// after, with nothing on screen saying so.
export function lockedMidTurn(harness: Harness, control: Control, busy: boolean): boolean {
  // An added agent's prompt blocks for the turn and nothing says what it
  // takes mid-prompt, so every pick waits for the turn to end.
  if (isAcpHarness(harness)) return busy;
  return busy && !LIVE[harness].includes(control);
}
