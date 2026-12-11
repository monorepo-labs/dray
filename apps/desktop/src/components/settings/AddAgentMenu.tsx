import { Plus } from "lucide-react";
import type { ReactNode } from "react";

import AgentIcon from "@/components/AgentIcon";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { AGENT_LABELS, HARNESS_ORDER } from "@/lib/model";
import type { Harness } from "@/types/events";

export type MoreAgent = { id: Exclude<Harness, "claude_code" | "codex">; label: string; icon: ReactNode };

/// The agents Dray runs beyond Claude Code and Codex, in the picker's order:
/// what Add agent offers wherever a machine's sign-ins are listed.
export const MORE_AGENTS: MoreAgent[] = HARNESS_ORDER.filter((h) => h !== "claude_code" && h !== "codex").map((h) => ({
  id: h as MoreAgent["id"],
  label: AGENT_LABELS[h],
  icon: <AgentIcon harness={h} brand className="size-4" />,
}));

/// Add agent: a menu of `agents`, each with its own icon, picked to sign that
/// agent in. Settings › Sandboxes and Settings › Cloud share it.
export default function AddAgentMenu({
  agents,
  onPick,
  label = "Add agent",
  variant = "ghost",
  disabled,
}: {
  agents: readonly MoreAgent[];
  onPick: (agent: MoreAgent["id"]) => void;
  label?: string;
  variant?: "ghost" | "secondary";
  disabled?: boolean;
}) {
  if (agents.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant={variant} size="sm" className="text-foreground" disabled={disabled}>
          <Plus />
          {label}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-50">
        {agents.map((agent) => (
          <DropdownMenuItem key={agent.id} className="gap-2 text-ui" onSelect={() => onPick(agent.id)}>
            {agent.icon}
            {agent.label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
