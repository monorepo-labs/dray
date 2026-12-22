import { SquareTerminal, Trash2 } from "lucide-react";
import { useRef, useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import AddAgentMenu from "@/components/settings/AddAgentMenu";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { inputClassName } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { rereadAgentAvailability, useAgentAvailability } from "@/hooks/useAgentAvailability";
import { setAgentEnabled, useAgentEnabled } from "@/hooks/useEnabledAgents";
import { invoke, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { AcpAgent, AgentAvailability, RegistryAgent } from "@/types/events";

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/// Add agent on Settings › Accounts: an agent off the ACP registry, installed
/// on `server`, or a command of the reader's own that speaks ACP.
export function AddAcpAgent({ server, onError }: { server: ServerId; onError: (error: string | null) => void }) {
  const availability = useAgentAvailability(server);
  // Each machine lists what installs on it, so a list is kept with its server
  // and a reply for one no longer picked is dropped.
  const [read, setRead] = useState<{ server: ServerId; list: RegistryAgent[] } | null>(null);
  const registry = read?.server === server ? read.list : null;
  const [registryError, setRegistryError] = useState<string | null>(null);
  const current = useRef(server);
  current.current = server;
  const [adding, setAdding] = useState(false);
  const [custom, setCustom] = useState(false);
  const added = new Set((availability ?? []).filter((a) => a.acp).map((a) => a.harness));

  const load = (open: boolean) => {
    if (!open || registry) return;
    setRegistryError(null);
    const asked = server;
    invoke<RegistryAgent[]>("acp_registry", {}, asked)
      .then((list) => current.current === asked && setRead({ server: asked, list }))
      .catch((err) => current.current === asked && setRegistryError(message(err)));
  };

  const add = async (command: string, args: Record<string, unknown>) => {
    setAdding(true);
    onError(null);
    try {
      await invoke<AcpAgent>(command, args, server);
      rereadAgentAvailability(server);
      return true;
    } catch (err) {
      onError(message(err));
      return false;
    } finally {
      setAdding(false);
    }
  };

  return (
    <>
      <AddAgentMenu
        agents={[]}
        onPick={() => {}}
        busy={adding}
        onOpenChange={load}
        acp={{
          registry: registry?.filter((r) => !added.has(`acp:${r.id}`)) ?? null,
          error: registryError,
          onRegistry: (agent) => void add("acp_agent_add", { id: agent.id }),
          onCustom: () => setCustom(true),
        }}
      />
      <CustomAgentDialog
        open={custom}
        onClose={() => setCustom(false)}
        onAdd={async (command) => {
          const done = await add("acp_agent_add_custom", { command });
          if (done) setCustom(false);
          return done;
        }}
      />
    </>
  );
}

function CustomAgentDialog({
  open,
  onClose,
  onAdd,
}: {
  open: boolean;
  onClose: () => void;
  onAdd: (command: string) => Promise<boolean>;
}) {
  const [command, setCommand] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    if (!command.trim() || busy) return;
    setBusy(true);
    if (await onAdd(command.trim())) setCommand("");
    setBusy(false);
  };
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent showClose className="sm:max-w-100">
        <DialogHeader>
          <DialogTitle>Add custom agent</DialogTitle>
        </DialogHeader>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <label className="flex flex-col gap-2 text-ui font-medium">
            Command
            <input
              autoFocus
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              placeholder="omp acp"
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              className={cn(inputClassName, "font-normal")}
            />
          </label>
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!command.trim() || busy}>
              {busy && <Spinner className="size-3.5" />}
              Add
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/// One section per agent added on `server`: its switch in the picker, what
/// runs, and Remove.
export function AcpAgentSections({ server, onError }: { server: ServerId; onError: (error: string | null) => void }) {
  const availability = useAgentAvailability(server);
  const added = (availability ?? []).filter((a) => a.acp);
  return (
    <>
      {added.map((agent) => (
        <AcpAgentSection key={agent.harness} agent={agent} server={server} onError={onError} />
      ))}
    </>
  );
}

function AcpAgentSection({
  agent,
  server,
  onError,
}: {
  agent: AgentAvailability;
  server: ServerId;
  onError: (error: string | null) => void;
}) {
  const on = useAgentEnabled(agent.harness);
  const [removing, setRemoving] = useState(false);
  const id = agent.harness.slice("acp:".length);
  const remove = async () => {
    setRemoving(true);
    onError(null);
    try {
      await invoke("acp_agent_remove", { id }, server);
      rereadAgentAvailability(server);
    } catch (err) {
      onError(message(err));
      setRemoving(false);
    }
  };
  return (
    <SettingsSection
      icon={<AgentIcon harness={agent.harness} />}
      title={agent.label}
      dim={!on}
      action={
        <span className="mr-1 flex items-center gap-1">
          <Tooltip>
            <TooltipTrigger asChild>
              <Button variant="ghost" size="icon-sm" aria-label={`Remove ${agent.label}`} disabled={removing} onClick={() => void remove()}>
                {removing ? <Spinner className="size-3.5" /> : <Trash2 className="size-3.5" />}
              </Button>
            </TooltipTrigger>
            <TooltipContent>Remove</TooltipContent>
          </Tooltip>
          <Switch
            aria-label={`Show ${agent.label} in the agent picker`}
            checked={on}
            onCheckedChange={(next) => setAgentEnabled(agent.harness, next)}
          />
        </span>
      }
    >
      {on && (
        <SettingsCard>
          <CardRow
            icon={
              <IconTile dim={!agent.available}>
                <SquareTerminal />
              </IconTile>
            }
            title={agent.acp?.command ?? (agent.acp?.version ? `Version ${agent.acp.version}` : agent.label)}
            dim={!agent.available}
            detail={agent.available ? null : "Not found"}
          />
        </SettingsCard>
      )}
    </SettingsSection>
  );
}
