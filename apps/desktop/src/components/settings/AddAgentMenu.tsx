import { Plus, SquareTerminal } from "lucide-react";
import type { ReactNode } from "react";

import AgentIcon from "@/components/AgentIcon";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import type { BuiltinHarness } from "@/lib/acpAgents";
import { AGENT_LABELS, HARNESS_ORDER } from "@/lib/model";
import { olderThan, SINCE } from "@/lib/serverUpdate";
import { cn } from "@/lib/utils";
import type { RegistryAgent, ServerInfo } from "@/types/events";

export type MoreAgent = { id: Exclude<BuiltinHarness, "claude_code" | "codex">; label: string; icon: ReactNode };

/// The agents Dray runs beyond Claude Code and Codex, in the picker's order:
/// what Add agent offers wherever a machine's sign-ins are listed.
export const MORE_AGENTS: MoreAgent[] = HARNESS_ORDER.filter((h) => h !== "claude_code" && h !== "codex").map((h) => ({
  id: h as MoreAgent["id"],
  label: AGENT_LABELS[h],
  icon: <AgentIcon harness={h} brand className="size-4" />,
}));

/// [`MORE_AGENTS`] a server can sign in: one older than omp's release
/// refuses it as no agent, which reads as a failure, not an update to take.
export const moreAgentsOn = (server: Pick<ServerInfo, "id" | "release"> | null | undefined) =>
  olderThan(server, SINCE.omp) ? MORE_AGENTS.filter((a) => a.id !== "omp") : MORE_AGENTS;

/// The ACP half of the menu: the registry's agents, and a command of the
/// reader's own. `null` registry is still loading.
export type AcpMenu = {
  registry: RegistryAgent[] | null;
  error: string | null;
  onRegistry: (agent: RegistryAgent) => void;
  onCustom: () => void;
};

/// Add agent: a menu of `agents`, each with its own icon, picked to sign that
/// agent in. Settings › Sandboxes and Settings › Cloud share it, and Settings
/// › Accounts adds the ACP registry and a custom command under it.
export default function AddAgentMenu({
  agents,
  onPick,
  acp,
  onOpenChange,
  label = "Add agent",
  variant = "ghost",
  disabled,
  busy,
}: {
  agents: readonly MoreAgent[];
  onPick: (agent: MoreAgent["id"]) => void;
  acp?: AcpMenu;
  onOpenChange?: (open: boolean) => void;
  label?: string;
  variant?: "ghost" | "secondary";
  disabled?: boolean;
  busy?: boolean;
}) {
  if (agents.length === 0 && !acp) return null;
  return (
    <DropdownMenu onOpenChange={onOpenChange}>
      <DropdownMenuTrigger asChild>
        <Button variant={variant} size="sm" className="text-foreground" disabled={disabled || busy}>
          {busy ? <Spinner className="size-3.5" /> : <Plus />}
          {label}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className={cn("min-w-50", acp && "max-h-96 overflow-y-auto")}>
        {agents.map((agent) => (
          <DropdownMenuItem key={agent.id} className="gap-2 text-ui" onSelect={() => onPick(agent.id)}>
            {agent.icon}
            {agent.label}
          </DropdownMenuItem>
        ))}
        {acp && (
          <>
            <DropdownMenuItem className="gap-2 text-ui" onSelect={acp.onCustom}>
              <SquareTerminal className="size-4" />
              Add custom
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">ACP registry</DropdownMenuLabel>
            {acp.registry === null && !acp.error && (
              <div className="flex h-8 items-center px-2">
                <Spinner className="size-3.5 text-muted-foreground" />
              </div>
            )}
            {acp.error && <p className="px-2 py-1 text-xs text-destructive">{acp.error}</p>}
            {acp.registry?.map((agent) => (
              <DropdownMenuItem key={agent.id} className="gap-2 text-ui" onSelect={() => acp.onRegistry(agent)}>
                <RegistryIcon agent={agent} />
                {agent.label}
              </DropdownMenuItem>
            ))}
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// A registry row's icon, taking the text colour as the built-in marks do.
function RegistryIcon({ agent }: { agent: RegistryAgent }) {
  if (!agent.icon) {
    return (
      <span className="flex size-4 shrink-0 items-center justify-center rounded-[4px] bg-current/15 text-[9px] font-semibold uppercase">
        {agent.label.slice(0, 1)}
      </span>
    );
  }
  const mask = `url("${agent.icon}") center / contain no-repeat`;
  return <span aria-hidden className="block size-4 shrink-0 bg-current" style={{ mask, WebkitMask: mask }} />;
}
