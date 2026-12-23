import { relativeTime } from "@/lib/format";
import type { Harness } from "@/types/events";

/// Remote MCP's UI, dev builds only until it goes live (#900).
/// `dray_proto::REMOTE_MCP` is the server's half; flip both together.
export const REMOTE_MCP = import.meta.env.DEV;

/// Which servers an assistant reaches: any the account may use, now and
/// later, or the ids ticked.
export type Reach = "any" | string[];

export type Assistant = {
  id: string;
  /// What it called itself when it connected: "Claude", "Codex".
  name: string;
  access: "full" | "read";
  servers: Reach;
  usedAt: string;
};

export type AssistantServer = { id: string; name: string; org: string };

/// The account's assistants as drayhq.com answers them, through
/// `mcp_assistants`.
export type Assistants = {
  /// The address every assistant connects to.
  url: string;
  assistants: Assistant[];
  servers: AssistantServer[];
};

const MARKS: [RegExp, Harness][] = [
  [/^claude/i, "claude_code"],
  [/^(chatgpt|codex|openai)/i, "codex"],
  [/^grok/i, "grok"],
];

/// Whose mark an assistant wears, or null for one Dray has none for: another
/// company's would say it is somebody it isn't.
export function markOf(name: string): Harness | null {
  return MARKS.find(([is]) => is.test(name.trim()))?.[1] ?? null;
}

export function usedSaid({ access, usedAt }: Pick<Assistant, "access" | "usedAt">): string {
  const at = relativeTime(usedAt);
  const used = at === "now" ? "Used just now" : /^\d+[mhd]$/.test(at) ? `Used ${at} ago` : `Used ${at}`;
  return access === "read" ? `Read only · ${used}` : used;
}

/// What the button says. A tick on a server the reader can't reach now has no
/// row to show for it, so it isn't counted.
export function reachSaid(reach: Reach, servers: AssistantServer[]): string {
  if (reach === "any") return "Any server";
  const on = servers.filter((s) => reach.includes(s.id)).length;
  return on === 0 ? "No servers" : on === 1 ? "1 server" : `${on} servers`;
}

/// A server's name, with its org where another shares the name.
export function serverLabel(server: AssistantServer, servers: AssistantServer[]): string {
  return servers.some((s) => s.id !== server.id && s.name === server.name) ? `${server.name} · ${server.org}` : server.name;
}
