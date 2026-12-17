import { channel } from "@/lib/channel";
import { invoke, type ServerId } from "@/lib/transport";
import type { AcpAgent, AcpInfo, AgentAvailability, ApprovalPolicy, Harness } from "@/types/events";

/// An agent Dray drives through a harness of its own, as opposed to one the
/// reader added over ACP (`acp:<id>`).
export type BuiltinHarness = Exclude<Harness, `acp:${string}`>;
export type AcpHarness = Extract<Harness, `acp:${string}`>;

export function isAcpHarness(harness: Harness): harness is AcpHarness {
  return harness.startsWith("acp:");
}

type Known = AcpInfo & { label: string };

/// What each server said about its added agents, merged: an id names the
/// same agent wherever it was added, so the newest answer wins.
const known = new Map<Harness, Known>();
const changed = channel<void>();

/// Takes in one server's availability answer.
export function noteAcpAgents(answer: AgentAvailability[]) {
  let moved = false;
  for (const agent of answer) {
    if (!agent.acp) continue;
    known.set(agent.harness, { ...agent.acp, label: agent.label });
    moved = true;
  }
  if (moved) changed.emit();
}

export const onAcpAgentsChanged = changed.subscribe;

export function acpInfo(harness: Harness): Known | undefined {
  return known.get(harness);
}

/// The name a reader knows an added agent by: its label where a server said
/// it, else its id.
export function acpLabel(harness: AcpHarness): string {
  return known.get(harness)?.label ?? harness.slice("acp:".length);
}

/// The stances an added agent can honour. Ask and Bypass until its modes
/// are known: Dray asks for every card, or answers every one itself.
export function acpStances(harness: AcpHarness): ApprovalPolicy[] {
  return known.get(harness)?.stances ?? ["manual", "bypassPermissions"];
}

/// Adds the agent `harness` names onto `to` where `from` added it and `to`
/// lacks it, so a task placed on a fresh machine runs the agent the reader
/// picked. Nothing for a built-in, or an agent `from` doesn't hold.
export async function carryAgent(harness: Harness, from: ServerId, to: ServerId): Promise<void> {
  if (!isAcpHarness(harness) || from === to) return;
  const id = harness.slice("acp:".length);
  const agent = (await invoke<AcpAgent[]>("acp_agents", {}, from)).find((a) => a.id === id);
  if (!agent) return;
  const there = await invoke<AcpAgent[]>("acp_agents", {}, to);
  if (there.some((a) => a.id === id)) return;
  await invoke<AcpAgent>("acp_agent_adopt", { agent }, to);
}
