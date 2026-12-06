import { useEffect } from "react";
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

/// How often typing asks again. The server stops a spare nobody wanted for ten
/// minutes, so this keeps one up while the reader writes and lets it go once
/// they walk away.
const AGAIN_AFTER_MS = 60_000;

/// Asks the server for a warm agent on `picks` while the new-task composer is
/// up, so the thread's first word skips the agent's start-up: on open, on any
/// pick or project change, and as the reader types. `null` asks nothing.
export function usePrewarm(picks: PrewarmPicks | null) {
  const key = picks && JSON.stringify(picks);
  useEffect(() => {
    if (!key) return;
    const args = JSON.parse(key) as PrewarmPicks;
    // A server from before the command answers `unknown command`; nothing is
    // lost but the head start.
    const ask = () => void invoke("prewarm_session", args).catch(() => {});
    ask();
    let last = Date.now();
    const typed = () => {
      if (Date.now() - last < AGAIN_AFTER_MS) return;
      last = Date.now();
      ask();
    };
    window.addEventListener("keydown", typed, true);
    return () => window.removeEventListener("keydown", typed, true);
  }, [key]);
}
