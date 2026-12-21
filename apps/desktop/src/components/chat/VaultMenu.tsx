import { KeyIcon, LockClosedIcon } from "@heroicons/react/16/solid";
import { Check, Search } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import MachineIcon from "@/components/MachineIcon";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { machineLabel } from "@/lib/serverSecrets";
import { matchSecrets, splitLikely } from "@/lib/secretPicker";
import type { ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";

/// One saved secret in the menu: on the card's own machine where `server` is
/// null, else on the machine named, which can't seal while `locked`.
export type VaultRow = { name: string; server: ServerId | null; locked?: boolean };

export function sameRow(a: VaultRow, b: VaultRow | null): boolean {
  return !!b && a.name === b.name && a.server === b.server;
}

/// The secret card's vault menu: a search, then the names nearest the asked
/// one under Likely, then every other saved one, the card's machine first and
/// any other's marked with it. Picking only changes what the card would send.
export default function VaultMenu({
  asked,
  rows,
  current,
  onPick,
  children,
  align = "start",
  alignOffset,
  sideOffset,
  disabled,
}: {
  asked: string;
  rows: VaultRow[];
  current: VaultRow | null;
  onPick: (row: VaultRow) => void;
  /// The trigger.
  children: ReactNode;
  align?: "start" | "end";
  alignOffset?: number;
  sideOffset?: number;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [inSearch, setInSearch] = useState(false);
  const picked = useRef(false);
  const contentRef = useRef<HTMLDivElement>(null);
  const shown = new Set(matchSecrets([...new Set(rows.map((r) => r.name))], query));
  const { likely, rest } = splitLikely(
    asked,
    rows.filter((r) => shown.has(r.name)),
  );
  // Enter in the search takes this one, so it reads as chosen while typing.
  const first = [...likely, ...rest].find((r) => !r.locked) ?? null;
  const pick = (row: VaultRow) => {
    picked.current = true;
    onPick(row);
  };

  const row = (r: VaultRow) => (
    <DropdownMenuItem
      key={`${r.server ?? ""}:${r.name}`}
      disabled={r.locked}
      onSelect={() => pick(r)}
      className={cn(
        "h-8 shrink-0 gap-2 rounded-lg px-2 py-0 text-left text-sm data-disabled:opacity-100",
        inSearch && sameRow(r, first) && "bg-accent text-accent-foreground",
      )}
    >
      <KeyIcon className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
      <span className={cn("min-w-0 flex-1 truncate font-mono", r.locked && "text-muted-foreground")}>{r.name}</span>
      {r.server !== null && (
        <span className="flex shrink-0 items-center gap-1 text-ui text-muted-foreground">
          {r.locked ? (
            <LockClosedIcon className="size-3" aria-label="Vault locked" />
          ) : (
            <MachineIcon server={r.server} className="size-3.5" />
          )}
          {machineLabel(r.server)}
        </span>
      )}
      {sameRow(r, current) && <Check className="size-4 shrink-0" aria-hidden />}
    </DropdownMenuItem>
  );

  return (
    <DropdownMenu
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) picked.current = false;
        else setQuery("");
      }}
    >
      <DropdownMenuTrigger asChild disabled={disabled}>
        {children}
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align={align}
        alignOffset={alignOffset}
        sideOffset={sideOffset}
        ref={contentRef}
        className="w-80 max-h-[min(26rem,var(--radix-dropdown-menu-content-available-height))]"
        // A pick swaps the card's controls, the trigger among them: the card
        // puts the caret on what it now sends.
        onCloseAutoFocus={(e) => {
          if (picked.current) e.preventDefault();
        }}
      >
        <label className="flex h-8 shrink-0 items-center gap-2 px-2 text-sm text-muted-foreground">
          <Search className="size-3.5 shrink-0" aria-hidden />
          <input
            autoFocus
            value={query}
            placeholder={`Search ${rows.length} saved`}
            aria-label="Search saved secrets"
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            autoComplete="off"
            className="min-w-0 flex-1 bg-transparent text-foreground outline-none placeholder:text-muted-foreground"
            onFocus={() => setInSearch(true)}
            onBlur={() => setInSearch(false)}
            onChange={(e) => setQuery(e.currentTarget.value)}
            // The menu's typeahead would otherwise eat every letter typed here.
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                if (first) {
                  pick(first);
                  setOpen(false);
                  setQuery("");
                }
                return;
              }
              // Radix moves into its items only from the content itself, never
              // from a field inside it, so the search hands focus over.
              if (e.key === "ArrowDown") {
                e.preventDefault();
                e.stopPropagation();
                contentRef.current?.querySelector<HTMLElement>("[role=menuitem]:not([data-disabled])")?.focus();
                return;
              }
              if (e.key !== "Escape") e.stopPropagation();
            }}
          />
        </label>
        {likely.length > 0 && (
          <div className="mt-1 flex flex-col">
            <p className="px-2 pb-1 text-xs text-muted-foreground">Likely</p>
            {likely.map(row)}
          </div>
        )}
        {rest.length > 0 && <div className={cn("flex flex-col", likely.length > 0 ? "mt-2" : "mt-1")}>{rest.map(row)}</div>}
        {likely.length + rest.length === 0 && (
          <p className="mt-1 px-2 py-1.5 text-ui text-muted-foreground">No saved secret matches.</p>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
