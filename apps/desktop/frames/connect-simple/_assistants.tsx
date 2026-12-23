import { ChevronDown, ExternalLink, Plus } from "lucide-react";
import { useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import { AgentsIcon } from "@/components/DrayIcons";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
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
import type { Harness } from "@/types/events";

import { EMAIL } from "./_parts";

const SERVERS = ["This Mac", "build-box", "Home Mac mini"];

type Assistant = { name: string; harness: Harness; used: string; servers: "any" | string[] };

const LIST: Assistant[] = [
  { name: "Claude", harness: "claude_code", used: "Used 5m ago", servers: "any" },
  { name: "Claude Code", harness: "claude_code", used: "Used 2h ago", servers: ["This Mac", "build-box"] },
  { name: "ChatGPT", harness: "codex", used: "Read only · Used 3d ago", servers: ["build-box"] },
];

/// What is signed in to the reader's Dray account, each with servers of its own.
export function Assistants({ open }: { open?: string }) {
  return (
    <SettingsSection
      icon={<AgentsIcon />}
      title={`Assistants on ${EMAIL}`}
      action={
        <Button variant="ghost" size="sm" className="pl-2">
          <Plus />
          Connect
        </Button>
      }
    >
      <SettingsCard>
        {LIST.map((a) => (
          <Row key={a.name} assistant={a} startOpen={a.name === open} />
        ))}
      </SettingsCard>
    </SettingsSection>
  );
}

// Several are picked in one visit, so a pick leaves the menu open.
const stay = (e: Event) => e.preventDefault();

function Row({ assistant, startOpen }: { assistant: Assistant; startOpen: boolean }) {
  const [access, setAccess] = useState(assistant.servers);
  const [asking, setAsking] = useState(false);
  return (
    <CardRow
      icon={
        <IconTile>
          <AgentIcon harness={assistant.harness} brand />
        </IconTile>
      }
      title={assistant.name}
      detail={assistant.used}
    >
      {asking ? (
        <CancelOrConfirm verb="Sign out" onCancel={() => setAsking(false)} onConfirm={() => setAsking(false)} />
      ) : (
        <>
          <DropdownMenu defaultOpen={startOpen} modal={false}>
            <DropdownMenuTrigger asChild>
              <Button variant="secondary" size="sm" className="pr-2">
                {access === "any" ? "Any server" : access.length === 1 ? "1 server" : `${access.length} servers`}
                <ChevronDown />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-auto min-w-60">
              <DropdownMenuRadioGroup
                value={access === "any" ? "any" : "only"}
                onValueChange={(v) => setAccess(v === "any" ? "any" : SERVERS)}
              >
                <DropdownMenuRadioItem value="any" onSelect={stay}>
                  Any of my servers
                </DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="only" onSelect={stay}>
                  Only selected servers
                </DropdownMenuRadioItem>
              </DropdownMenuRadioGroup>
              {access !== "any" && (
                <>
                  <DropdownMenuSeparator />
                  {SERVERS.map((name) => (
                    <DropdownMenuCheckboxItem
                      key={name}
                      checked={access.includes(name)}
                      onSelect={stay}
                      onCheckedChange={(on) => setAccess(on ? [...access, name] : access.filter((n) => n !== name))}
                    >
                      {name}
                    </DropdownMenuCheckboxItem>
                  ))}
                  <DropdownMenuSeparator />
                  <DropdownMenuItem className="text-muted-foreground">
                    Don&apos;t see a server?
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
