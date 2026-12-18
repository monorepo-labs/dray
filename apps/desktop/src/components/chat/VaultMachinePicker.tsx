import { ChevronDown, Server } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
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
  return { choices, current, pick: setPicked, onTask: current.place === "task", noPassphrase };
}

/// The machine named beside Save to Vault, a menu where there are two.
export function VaultMachinePicker({
  choices,
  current,
  onPick,
  disabled,
  className,
}: {
  choices: VaultChoice[];
  current: VaultChoice;
  onPick: (place: VaultPlace) => void;
  disabled?: boolean;
  className?: string;
}) {
  const face = (
    <>
      <Server className="size-3.5 shrink-0" aria-hidden />
      <span className="truncate">{current.label}</span>
    </>
  );
  if (choices.length < 2) {
    return <span className={cn("flex h-6 min-w-0 items-center gap-1 text-muted-foreground", className)}>{face}</span>;
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="xs"
          disabled={disabled}
          aria-label={`Save to Vault on ${current.label}`}
          className={cn("min-w-0 max-w-48 text-sm font-normal text-muted-foreground", className)}
        >
          {face}
          <ChevronDown className="size-3.5 shrink-0" aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        <DropdownMenuRadioGroup value={current.place} onValueChange={(v) => onPick(v as VaultPlace)}>
          {choices.map((c) => (
            <DropdownMenuRadioItem key={c.place} value={c.place}>
              {c.label}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
