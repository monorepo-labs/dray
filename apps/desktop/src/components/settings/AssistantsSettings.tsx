import { openUrl } from "@tauri-apps/plugin-opener";
import { Bot, Check, ChevronDown, Copy, ExternalLink, Plus } from "lucide-react";
import { useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import { AgentsIcon } from "@/components/DrayIcons";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useAssistants } from "@/hooks/useAssistants";
import { useCopied } from "@/hooks/useCopied";
import { useDrayAccount } from "@/hooks/useOrgLink";
import { markOf, reachSaid, serverLabel, usedSaid, type Assistant, type AssistantServer, type Reach } from "@/lib/assistants";
import { CONNECT_ASSISTANT_PROMPT, SERVERS_FOR_ASSISTANTS_URL } from "@/lib/copyPrompts";

/// The assistants connected to the reader's Dray account, each with servers
/// of its own. Draws nothing signed out, or where the site runs no MCP
/// service.
export default function AssistantsSettings({ connected }: { connected: boolean }) {
  const user = useDrayAccount(connected)?.user ?? null;
  const { found, error, setServers, signOut } = useAssistants(user?.id ?? null);
  const [connecting, setConnecting] = useState(false);

  if (!user || !found) return null;
  return (
    <SettingsSection
      icon={<AgentsIcon />}
      title={`Assistants on ${user.email ?? user.name}`}
      action={
        <Button variant="ghost" size="sm" className="pl-2" onClick={() => setConnecting(true)}>
          <Plus />
          Connect
        </Button>
      }
    >
      <SettingsCard>
        {found.assistants.map((a) => (
          <AssistantRow
            key={a.id}
            assistant={a}
            servers={found.servers}
            error={error?.id === a.id ? error.said : null}
            onReach={(servers) => setServers(a.id, servers)}
            onSignOut={() => signOut(a.id)}
          />
        ))}
        {found.assistants.length === 0 && (
          <CardRow title={<span className="font-normal text-muted-foreground">No assistants connected</span>} />
        )}
      </SettingsCard>
      {connecting && <ConnectAssistantDialog url={found.url} onClose={() => setConnecting(false)} />}
    </SettingsSection>
  );
}

// Several are picked in one visit, so a pick leaves the menu open.
const stay = (e: Event) => e.preventDefault();

function AssistantRow({
  assistant,
  servers,
  error,
  onReach,
  onSignOut,
}: {
  assistant: Assistant;
  servers: AssistantServer[];
  error: string | null;
  onReach: (servers: Reach) => void;
  onSignOut: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const mark = markOf(assistant.name);
  const reach = assistant.servers;
  return (
    <CardRow
      icon={<IconTile>{mark ? <AgentIcon harness={mark} brand /> : <Bot />}</IconTile>}
      title={assistant.name}
      detail={error ? <span className="text-destructive">{error}</span> : usedSaid(assistant)}
    >
      {asking ? (
        <CancelOrConfirm
          verb="Sign out"
          autoFocus
          onCancel={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            onSignOut();
          }}
        />
      ) : (
        <>
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <Button variant="secondary" size="sm" className="pr-2" aria-label={`Servers for ${assistant.name}`}>
                {reachSaid(reach, servers)}
                <ChevronDown />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-auto min-w-60">
              <DropdownMenuRadioGroup
                value={reach === "any" ? "any" : "only"}
                onValueChange={(v) => {
                  if (v === "any") onReach("any");
                  else if (reach === "any") onReach(servers.map((s) => s.id));
                }}
              >
                <DropdownMenuRadioItem value="any" onSelect={stay}>
                  Any of my servers
                </DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="only" onSelect={stay}>
                  Only selected servers
                </DropdownMenuRadioItem>
              </DropdownMenuRadioGroup>
              {reach !== "any" && (
                <>
                  <DropdownMenuSeparator />
                  {servers.map((s) => (
                    <DropdownMenuCheckboxItem
                      key={s.id}
                      checked={reach.includes(s.id)}
                      onSelect={stay}
                      onCheckedChange={(on) => onReach(on ? [...reach, s.id] : reach.filter((id) => id !== s.id))}
                    >
                      {serverLabel(s, servers)}
                    </DropdownMenuCheckboxItem>
                  ))}
                  {servers.length > 0 && <DropdownMenuSeparator />}
                  <DropdownMenuItem
                    className="text-muted-foreground"
                    onSelect={() => void openUrl(SERVERS_FOR_ASSISTANTS_URL).catch(console.error)}
                  >
                    Don't see a server?
                    <ExternalLink className="ml-auto size-3.5" />
                  </DropdownMenuItem>
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
          <Button variant="ghost" size="sm" onClick={() => setAsking(true)}>
            Sign out
          </Button>
        </>
      )}
    </CardRow>
  );
}

function ConnectAssistantDialog({ url, onClose }: { url: string; onClose: () => void }) {
  const [copied, copy] = useCopied<"url" | "prompt">();
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent
        className="max-w-110 grid-cols-[minmax(0,1fr)]"
        onOpenAutoFocus={(e) => e.preventDefault()}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle>Connect an assistant</DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-2">
          <span className="text-ui text-muted-foreground">Custom connector</span>
          <div className="flex h-8 w-full min-w-0 items-center gap-2 rounded-md border border-border pr-1 pl-3 dark:border-input">
            <span className="min-w-0 flex-1 truncate text-ui">{url}</span>
            <Button variant="ghost" size="icon-xs" aria-label="Copy address" onClick={() => void copy(url, "url")}>
              {copied === "url" ? <Check /> : <Copy />}
            </Button>
          </div>
        </div>
        <div className="flex items-center justify-between">
          <span className="text-ui text-muted-foreground">Coding agent</span>
          <Button variant="secondary" size="sm" onClick={() => void copy(CONNECT_ASSISTANT_PROMPT, "prompt")}>
            {copied === "prompt" ? "Copied" : "Copy prompt"}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
