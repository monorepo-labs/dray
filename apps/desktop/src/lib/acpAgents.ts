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

/// Whether a fork can run in a new worktree. OpenCode and added agents keep a
/// conversation in the folder it started in, so `SessionManager::fork` refuses.
export function forksIntoWorktree(harness: Harness): boolean {
  return harness !== "opencode" && !isAcpHarness(harness);
}

type Known = AcpInfo & { label: string };

/// What each server said about its added agents. Kept per server: ids are
/// picked per machine, and one agent's modes differ by version.
const known = new Map<ServerId, Map<Harness, Known>>();
const changed = channel<void>();

/// Takes in one server's availability answer, in place of its last one.
export function noteAcpAgents(server: ServerId, answer: AgentAvailability[]) {
  const mine = new Map<Harness, Known>();
  for (const agent of answer) if (agent.acp) mine.set(agent.harness, { ...agent.acp, label: agent.label });
  if (!mine.size && !known.get(server)?.size) return;
  known.set(server, mine);
  changed.emit();
}

export const onAcpAgentsChanged = changed.subscribe;

/// `server`'s word on the agent, else any server's: a machine a task was
/// just carried to has said nothing yet.
export function acpInfo(harness: Harness, server?: ServerId): Known | undefined {
  const own = server === undefined ? undefined : known.get(server)?.get(harness);
  if (own) return own;
  for (const list of known.values()) {
    const found = list.get(harness);
    if (found) return found;
  }
  return undefined;
}

/// The name a reader knows an added agent by: its label where a server said
/// it, else its id.
export function acpLabel(harness: AcpHarness): string {
  return acpInfo(harness)?.label ?? harness.slice("acp:".length);
}

/// The stances an added agent can honour on `server`. Ask and Bypass until
/// its modes are known: Dray asks for every card, or answers every one itself.
export function acpStances(harness: AcpHarness, server?: ServerId): ApprovalPolicy[] {
  return acpInfo(harness, server)?.stances ?? ["manual", "bypassPermissions"];
}

/// Adds the agent `harness` names onto `to` where `from` added it and `to`
/// lacks it, so a task placed on a fresh machine runs the agent the reader
/// picked. Nothing for a built-in, or an agent `from` doesn't hold.
export async function carryAgent(harness: Harness, from: ServerId, to: ServerId): Promise<void> {
  if (!isAcpHarness(harness) || from === to) return;
  const id = harness.slice("acp:".length);
  const agent = (await invoke<AcpAgent[]>("acp_agents", {}, from)).find((a) => a.id === id);
  if (!agent) return;
  const there = (await invoke<AcpAgent[]>("acp_agents", {}, to)).find((a) => a.id === id);
  if (!there) {
    await invoke<AcpAgent>("acp_agent_adopt", { agent }, to);
    return;
  }
  // Ids are picked per machine, so the same one may name another agent there.
  if (!sameAgent(there, agent)) {
    throw new Error(`${id} names another agent on that machine; remove it there, or add this one under another name`);
  }
}

/// `same_agent` in acp_agent.rs: one registry entry, or one command (by file
/// name, its folder being the machine's) with the same arguments and env.
export function sameAgent(a: AcpAgent, b: AcpAgent): boolean {
  if (a.fromRegistry || b.fromRegistry) return a.fromRegistry === b.fromRegistry;
  const name = (command: string) => command.split(/[\\/]/).pop();
  const env = (e: AcpAgent["env"]) => JSON.stringify(Object.entries(e ?? {}).sort());
  return name(a.command) === name(b.command) && a.args.join("\0") === b.args.join("\0") && env(a.env) === env(b.env);
}
