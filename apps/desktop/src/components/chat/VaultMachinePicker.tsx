import { ChevronDown } from "lucide-react";
import { useState } from "react";

import BotAvatar from "@/components/BotAvatar";
import MachineIcon, { MachineIconNamed } from "@/components/MachineIcon";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useSecretParties } from "@/hooks/useSecretParties";
import { seededAvatar } from "@/lib/botAvatar";
import { machineLabel } from "@/lib/serverSecrets";
import { useVault } from "@/lib/serverVault";
import { serverOfSession } from "@/lib/transport";
import { cn } from "@/lib/utils";
import { vaultChoices, type VaultChoice, type VaultPlace } from "@/lib/vaultChoices";
import type { SecretTask } from "@/types/events";

/// The vault a card's Save to Vault keeps the value in, picked on the card.
/// Nothing records where it went: a bot's task looks on its own machine and
/// then the bot's whenever it asks again.
export function useVaultPick(sessionId: string, task?: SecretTask) {
  const server = serverOfSession(sessionId);
  const choices = vaultChoices(machineLabel(server), task);
  const [picked, setPicked] = useState<VaultPlace | null>(null);
  const current = choices.find((c) => c.place === picked) ?? choices[0];
  const vault = useVault(server);
  // A first save on a vault with no passphrase sets one, on whichever machine keeps it.
  const noPassphrase = current.place === "task" ? !!task?.noPassphrase : vault?.state === "no_passphrase";
  // A save into a locked passphrase vault carries its passphrase, which opens it.
  const locked = current.place === "task" ? !!task?.locked : vault?.state === "locked" && vault.keeper === "passphrase";
  return { choices, current, pick: setPicked, onTask: current.place === "task", noPassphrase, locked };
}

/// The machine named beside Save to Vault, a menu where there are two. The
/// bot's own machine carries the bot's face in the menu.
export function VaultMachinePicker({
  sessionId,
  task,
  choices,
  current,
  onPick,
  disabled,
  className,
}: {
  sessionId: string;
  task?: SecretTask;
  choices: VaultChoice[];
  current: VaultChoice;
  onPick: (place: VaultPlace) => void;
  disabled?: boolean;
  className?: string;
}) {
  const bot = useSecretParties().botOf(task?.sessionId ?? "");
  const icon = (c: VaultChoice) =>
    c.place === "card" ? (
      <MachineIcon server={serverOfSession(sessionId)} className="size-3.5 shrink-0" />
    ) : (
      <MachineIconNamed name={c.label} className="size-3.5 shrink-0" />
    );
  if (choices.length < 2) {
    return (
      <span className={cn("flex h-7 min-w-0 items-center gap-1.5 text-ui font-medium text-foreground", className)}>
        {icon(current)}
        <span className="truncate">{current.label}</span>
      </span>
    );
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={disabled}
          aria-label={`Save to Vault on ${current.label}`}
          className={cn("min-w-0 max-w-48 shrink gap-1.5 text-foreground", className)}
        >
          {icon(current)}
          <span className="truncate">{current.label}</span>
          <ChevronDown className="size-3 shrink-0" aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="min-w-56">
        <DropdownMenuRadioGroup value={current.place} onValueChange={(v) => onPick(v as VaultPlace)}>
          {choices.map((c) => (
            <DropdownMenuRadioItem key={c.place} value={c.place} className="gap-2">
              {icon(c)}
              <span className="min-w-0 flex-1 truncate">{c.label}</span>
              {c.place === "card" && bot && (
                <BotAvatar still seed={bot.id} avatar={bot.avatar ?? seededAvatar(bot.id)} className="block size-4 shrink-0" />
              )}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
