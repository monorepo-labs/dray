import { acpStances, isAcpHarness } from "@/lib/acpAgents";
import type { ApprovalPolicy, Harness } from "@/types/events";
import type { ServerId } from "@/lib/transport";

/// The stances a harness can actually honour, for one that cannot honour them
/// all. Absent means every stance in the picker applies.
///
/// Codex has no plan mode: its own three are ask / approve-for-me / full
/// access, and `plan` maps onto read-only-and-ask — close, but a stance Codex
/// never names, so offering it would promise a mode it does not have.
///
/// pi honours **none of them**, so it draws no picker at all. It has no
/// permission system of its own — it runs what the model asks for, and the gate
/// belongs to an extension the reader installs and configures themselves. Both
/// popular ones are configured by a `config.json` on disk, at global and
/// project scope, with no flag, env var or runtime setter to hand them a stance
/// through; so a picker here could only ever have set something they do not
/// read. Once one is installed its own asks arrive on the ask channel and are
/// drawn like any other, which is the whole of the reader-facing surface.
///
/// `plan` was offered and withdrawn. It was the one stance pi could enforce —
/// `--tools read,grep,find,ls` at spawn, fixed for the process and covering
/// extension tools too — but a lone read-only switch is not a permission mode,
/// and beside it `bypassPermissions` named a bypass Dray does not perform. The
/// enforcement stays in `pi.rs`, so a session already recorded `plan` still
/// runs read-only rather than quietly running ungated.
///
/// fx exposes three modes over ACP — `auto`, `ask` and `full-access` — since
/// 0.0.14; earlier builds had no bypass. It has no plan mode and no `dontAsk`.
const HONOURED: Partial<Record<Harness, ApprovalPolicy[]>> = {
  codex: ["bypassPermissions", "manual", "auto"],
  pi: [],
  // omp's own `--approval-mode`, fixed at spawn: `always-ask` for Ask, `write`
  // for Auto, `yolo` for Bypass, and Plan a read-only tool allowlist. `dontAsk`
  // falls to Bypass below, which omp.rs runs it as.
  omp: ["manual", "auto", "plan", "bypassPermissions"],
  fx: ["manual", "auto", "bypassPermissions"],
  // Three, and `plan` is the one missing: grok has a plan *mode* of its own
  // that it enters by asking (`_x.ai/exit_plan_mode` raises the card), which is
  // the model's decision rather than a stance the composer can set it to.
  grok: ["manual", "auto", "bypassPermissions"],
  // Four, as OpenCode permission rules set at spawn: Plan is its `plan` agent,
  // Auto lets edits through and asks for shell and web. No `dontAsk`.
  opencode: ["manual", "auto", "plan", "bypassPermissions"],
  // agy's own modes: `default` asks before commands, `auto` before anything
  // irreversible, `plan` plans; Bypass is its skip-permissions flag.
  antigravity: ["manual", "auto", "plan", "bypassPermissions"],
};

/// The stance a harness actually runs when handed one it does not honour.
///
/// fx: `dontAsk` falls to `auto`, which fx.rs runs it as. `plan` is narrower
/// than anything fx has and falls the other way, to `manual` — fx.rs runs
/// that as `ask`, and a spawned session inheriting `plan` must never come out
/// freer than its parent.
///
/// Codex: the same two, for the same reason. codex.rs runs an inherited `plan`
/// read-only and `dontAsk` inside the sandbox, so the default below — full
/// access, nothing asked — widened both on the first send from the composer.
const FALLBACK: Partial<Record<Harness, (mode: ApprovalPolicy) => ApprovalPolicy>> = {
  codex: (mode) => (mode === "plan" ? "manual" : "auto"),
  fx: (mode) => (mode === "plan" ? "manual" : "auto"),
  // `plan` is the only stance grok does not honour, and it must fall to the
  // *narrowest* thing grok has rather than to the default below it: a spawned
  // session inherits its parent's stance, so a `plan` parent landing on
  // `bypassPermissions` would come out ungated by inheriting a narrower one.
  grok: (mode) => (mode === "plan" ? "manual" : "bypassPermissions"),
  // `dontAsk` is the only one missing, and opencode.rs runs it as Auto.
  opencode: () => "auto",
  // `dontAsk` is the only one missing, and antigravity.rs runs it as Auto.
  antigravity: () => "auto",
};

/// Whether this harness honours this stance.
export function honoursMode(harness: Harness, mode: ApprovalPolicy, server?: ServerId): boolean {
  const honoured = isAcpHarness(harness) ? acpStances(harness, server) : HONOURED[harness];
  return !honoured || honoured.includes(mode);
}

/// The stance to record for a session, given the one the composer holds.
///
/// A session can arrive on a stance its harness does not honour — a spawned one
/// takes its parent's, and a parent on another harness had four to choose
/// from — so this is not merely the picker's own filter restated. Written into
/// the index, so it has to be what is *actually happening*: recording `auto`
/// for a pi session running ungated is a lie a later build could read back and
/// believe.
///
/// A harness with no entry in `FALLBACK` falls to the most permissive stance
/// rather than the most restrictive, because for pi — the one left — that is
/// what the CLI will do. A session recorded `plan` that is not passed `--tools`
/// would be the same lie pointed the other way, and the more alarming direction
/// to be wrong in.
export function stanceFor(harness: Harness, mode: ApprovalPolicy, server?: ServerId): ApprovalPolicy {
  if (honoursMode(harness, mode, server)) return mode;
  // An added agent's narrowest stance is Ask, which it always has.
  if (isAcpHarness(harness)) return "manual";
  return FALLBACK[harness]?.(mode) ?? "bypassPermissions";
}

/// [`stanceFor`] for a send to a task that already exists. A pi task recorded
/// `plan` keeps it: pi.rs runs it read-only, and it got there by moving from a
/// `plan` task, which must not come out able to write. A new pi task never
/// takes `plan` from the saved default, since pi draws no stance control to
/// leave it by.
export function taskStance(harness: Harness, mode: ApprovalPolicy, server?: ServerId): ApprovalPolicy {
  return harness === "pi" && mode === "plan" ? "plan" : stanceFor(harness, mode, server);
}
