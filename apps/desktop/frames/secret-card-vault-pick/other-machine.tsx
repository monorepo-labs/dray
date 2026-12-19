import { KeyIcon, LockClosedIcon, ShieldCheckIcon } from "@heroicons/react/16/solid";
import { Check, ChevronDown, Search, X } from "lucide-react";
import { type ReactNode } from "react";

import { LaptopIcon, ServersIcon } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { TooltipProvider } from "@/components/ui/tooltip";
import { IconToggle } from "@/components/settings/SettingsCard";
import { NewBotIcon } from "@/components/icons/SidebarIcons";

/// Static stand-ins for SecretRequest's pieces, drawn with its own classes, so
/// each direction differs only where it means to.

const ASKED = "MIRROR_AI_GATEWAY_KEY";
const REASON = "Mirror's renderer calls the AI Gateway for image fills.";
/// This Mac's vault: nothing within closest_name's reach of ASKED.
const SAVED = [
  "GITHUB_TOKEN",
  "NPM_TOKEN",
  "OPENAI_API_KEY",
  "RESEND_API_KEY",
  "VERCEL_AI_GATEWAY",
  "VERCEL_AI_GATEWAY_URL",
  "VERCEL_TOKEN",
];
/// Shares a word that isn't a kind word (AI, GATEWAY), ranked first.
const NEAR = ["VERCEL_AI_GATEWAY", "VERCEL_AI_GATEWAY_URL"];

/// A canvas of cards side by side, each under a caption.
function Board({ title, note, children }: { title: string; note: string; children: ReactNode }) {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <header className="mb-8 flex max-w-3xl flex-col gap-1.5">
          <h1 className="text-lg font-semibold">{title}</h1>
          <p className="text-sm text-muted-foreground">{note}</p>
        </header>
        <div className="flex flex-wrap items-start gap-10">{children}</div>
      </main>
    </TooltipProvider>
  );
}

function Shot({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <div className="flex w-[512px] flex-col gap-3">
      <p className="text-ui font-medium text-muted-foreground">{caption}</p>
      {children}
    </div>
  );
}

/// The single-name card's shell: header, reason, body, life line.
function Card({
  children,
  life,
  locked,
  asked = ASKED,
  reason = REASON,
  asker,
}: {
  children: ReactNode;
  life: string;
  locked?: boolean;
  asked?: string;
  reason?: string;
  /// A bot's card: the task that asked, above the title.
  asker?: ReactNode;
}) {
  return (
    <div className="flex w-full max-w-lg flex-col gap-2 self-start">
      <div className="flex w-full flex-col gap-[18px] rounded-[18px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[13px] pb-[15px] shadow-[var(--shadow-raised-card,var(--shadow-card))]">
        <div className="flex min-w-0 flex-col gap-1.5">
          {asker && <div className="mb-0.5">{asker}</div>}
          <div className="flex items-start gap-3">
            <div className="flex min-w-0 flex-1 items-start gap-1.5">
              <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
              <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">{asked}</p>
              {locked && <LockClosedIcon className="my-0.5 size-4 shrink-0 text-muted-foreground" />}
            </div>
            <Button type="button" variant="ghost" size="icon-xs" aria-label="Decline" className="-my-0.5 shrink-0 rounded-lg text-muted-foreground">
              <X className="size-3.5" />
            </Button>
          </div>
          <p className="text-sm leading-5 text-muted-foreground">{reason}</p>
        </div>
        <div className="flex flex-col gap-3">{children}</div>
      </div>
      <p className="px-[15px] text-ui text-muted-foreground">{life}</p>
    </div>
  );
}

const LIFE_SAVED = "Kept out of chat and logs. Saved on This Mac.";

function ShareButton({ disabled = true }: { disabled?: boolean }) {
  return (
    <Button size="sm" className="h-8 shrink-0 disabled:opacity-100" disabled={disabled}>
      <ShieldCheckIcon className="size-4" aria-hidden />
      Share
    </Button>
  );
}

function PasteInput({ trailing, placeholder = "Paste the value" }: { trailing?: ReactNode; placeholder?: string }) {
  const input = (
    <Input
      placeholder={placeholder}
      className={`h-8 rounded-lg px-2.5 text-sm leading-[18px] md:text-sm ${trailing ? "pr-9" : ""}`}
    />
  );
  if (!trailing) return input;
  return (
    <div className="relative min-w-0 flex-1">
      {input}
      <span className="absolute top-1/2 right-1 flex -translate-y-1/2">{trailing}</span>
    </div>
  );
}

/// Save to Vault with This Mac, then Auto: the paste state's second row.
function PasteOptions({ extra, machine }: { extra?: ReactNode; machine?: string }) {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground">
      <div className="flex min-w-0 items-center gap-2">
        <span className="flex shrink-0 items-center gap-2">
          <Switch checked />
          Save to Vault
        </span>
        <MachineLabel machine={machine} />
      </div>
      <span className="flex items-center gap-2">
        <Switch checked={false} />
        Let agents use it without asking you
      </span>
      {extra}
    </div>
  );
}

function AutoOnly() {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground">
      <span className="flex items-center gap-2">
        <Switch checked={false} />
        Let agents use it without asking you
      </span>
    </div>
  );
}

function MachineLabel({ machine }: { machine?: string }) {
  return (
    <span className="flex h-7 min-w-0 items-center gap-1.5 text-ui font-medium text-foreground">
      {machine ? <ServersIcon className="size-3.5 shrink-0" aria-hidden /> : <LaptopIcon className="size-3.5 shrink-0" aria-hidden />}
      <span className="truncate">{machine ?? "This Mac"}</span>
    </span>
  );
}

/// The saved state's main row, as it is today: Use saved, its ⌄, Paste a new one.
function SavedRow({ pick }: { pick: string }) {
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <div className="flex min-w-0 gap-0.5">
        <Button size="sm" className="h-8 min-w-0 rounded-r-none">
          <KeyIcon className="size-4" />
          <span className="truncate">Use saved {pick}</span>
        </Button>
        <Button aria-label="Pick another saved secret" size="icon-sm" className="size-8 rounded-l-none">
          <ChevronDown />
        </Button>
      </div>
      <Button variant="ghost" size="sm" className="h-8 shrink-0 text-sm">
        Paste a new one
      </Button>
    </div>
  );
}

/// SecretPicker's dialog drawn in place, without its portal and scrim.
function PickerSheet({
  children,
  searchable,
  asked = ASKED,
}: {
  children: ReactNode;
  searchable?: boolean;
  asked?: string;
}) {
  return (
    <div className="grid w-full max-w-100 grid-cols-[minmax(0,1fr)] gap-3 rounded-xl border border-border bg-popover p-5 text-popover-foreground shadow-lg">
      <div className="flex flex-col gap-1.5">
        <p className="text-ui font-medium">Use a saved secret</p>
        <p className="text-ui text-muted-foreground">
          Saved on This Mac. The agent gets it as <span className="font-mono">{asked}</span>.
        </p>
      </div>
      {searchable && (
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" aria-hidden />
          <Input placeholder="Search secrets" className="pl-8" />
        </div>
      )}
      <div className="-mx-2 flex flex-col">{children}</div>
    </div>
  );
}

function PickerRow({
  name,
  ticked,
  focused,
  machine,
  locked,
}: {
  name: string;
  ticked?: boolean;
  focused?: boolean;
  /// Saved on another machine than the card's: its name, trailing the row.
  machine?: string;
  locked?: boolean;
}) {
  return (
    <div
      className={`flex h-8 shrink-0 items-center gap-2 rounded-lg px-2 text-left text-sm ${focused ? "bg-accent text-accent-foreground" : ""}`}
    >
      <KeyIcon className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
      <span className={`min-w-0 flex-1 truncate font-mono ${locked ? "text-muted-foreground" : ""}`}>{name}</span>
      {machine && (
        <span className="flex shrink-0 items-center gap-1 text-ui text-muted-foreground">
          {locked ? <LockClosedIcon className="size-3" aria-hidden /> : <LaptopIcon className="size-3.5" aria-hidden />}
          {machine}
        </span>
      )}
      {ticked && <Check className="size-4 shrink-0" aria-hidden />}
    </div>
  );
}

/// D's menu: search first, Likely under it, a gap, then the rest. No rules
/// between them; the popover is the dropdown's own.
function VaultMenu({
  likely,
  rest,
  count,
}: {
  likely: { name: string; machine?: string; locked?: boolean }[];
  rest: { name: string; machine?: string; locked?: boolean }[];
  count: number;
}) {
  return (
    <div className="flex w-80 flex-col rounded-lg bg-popover p-1 text-popover-foreground shadow-md ring-1 ring-foreground/10 backdrop-blur-xl">
      <div className="flex h-8 shrink-0 items-center gap-2 px-2 text-sm text-muted-foreground">
        <Search className="size-3.5 shrink-0" aria-hidden />
        Search {count} saved
      </div>
      {likely.length > 0 && (
        <div className="mt-1 flex flex-col">
          <p className="px-2 pb-1 text-xs text-muted-foreground">Likely</p>
          {likely.map((r, i) => (
            <PickerRow key={r.name + r.machine} {...r} focused={i === 0 && !r.locked} />
          ))}
        </div>
      )}
      <div className="mt-2 flex flex-col">
        {rest.map((r) => (
          <PickerRow key={r.name + r.machine} {...r} />
        ))}
      </div>
    </div>
  );
}

/// The several-names card: one tile, a row per name with its field and the
/// two icon toggles, Share under it.
function GroupCard({ rows }: { rows: { name: string; control: ReactNode; toggles?: boolean }[] }) {
  return (
    <div className="flex w-full max-w-lg flex-col gap-2 self-start">
      <div className="flex w-full flex-col gap-3 rounded-[16px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[11px] pb-[15px] shadow-[var(--shadow-raised-card,var(--shadow-card))]">
        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex items-start gap-3">
            <div className="flex min-w-0 flex-1 items-start gap-1.5">
              <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
              <p className="min-w-0 text-sm leading-5 font-medium">AI Gateway</p>
            </div>
            <Button variant="ghost" size="icon-xs" aria-label="Decline" className="-my-0.5 shrink-0 rounded-lg text-muted-foreground">
              <X className="size-3.5" />
            </Button>
          </div>
          <p className="text-sm leading-5 text-muted-foreground">{REASON}</p>
        </div>
        <div className="-mx-3 flex flex-col divide-y divide-[var(--permission-card,var(--card))] rounded-[16px] bg-(--veil-raised)">
          {rows.map((r) => (
            <div key={r.name} className="flex flex-col gap-2 px-3 py-2">
              <div className="flex min-w-0 items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-sm font-medium">{r.name}</span>
                <Button variant="ghost" size="icon-xs" aria-label={`Decline ${r.name}`} className="-my-0.5 shrink-0 rounded-lg text-muted-foreground">
                  <X className="size-3.5" />
                </Button>
              </div>
              <div className="flex min-w-0 items-center gap-2 pb-1 text-sm text-foreground">
                {r.control}
                {r.toggles === false ? (
                  <span className="size-8 shrink-0" />
                ) : (
                  <IconToggle on tip="Save to Vault" icon={<LockClosedIcon />} onPress={() => {}} />
                )}
                <IconToggle on={false} tip="Let agents use it without asking you" icon={<NewBotIcon />} onPress={() => {}} />
              </div>
            </div>
          ))}
        </div>
        <div className="flex min-w-0 items-center gap-2">
          <ShareButton />
          <MachineLabel />
        </div>
      </div>
      <p className="px-[15px] text-ui text-muted-foreground">{LIFE_SAVED}</p>
    </div>
  );
}

/// A group row's saved field, shaped like the input it stands in for.
function SavedField({ pick }: { pick: string }) {
  return (
    <div className="flex min-w-0 flex-1 items-center gap-2">
      <div className="flex h-8 min-w-0 flex-1 items-center gap-1.5 rounded-lg border border-input bg-transparent px-2.5 text-sm dark:bg-input/30">
        <KeyIcon className="size-4 shrink-0" aria-hidden />
        <span className="min-w-0 flex-1 truncate">Use saved {pick}</span>
        <ChevronDown className="size-4 shrink-0 text-muted-foreground" aria-hidden />
      </div>
      <Button variant="ghost" size="sm" className="h-8 shrink-0 text-muted-foreground">
        Paste a new one
      </Button>
    </div>
  );
}

const OTHER = "MIRROR_AI_GATEWAY_URL";

export const frame = { id: "Wf0CD", title: "D on another machine: the Mac's vault in the menu", width: 1280, status: "final" };

const VPS = "vps-fdc50c31";
/// The VPS's own vault: nothing near the asked name.
const HERE = ["DATABASE_URL", "RESEND_API_KEY"];
/// RESEND_API_KEY on both is two secrets, so the Mac's stays, marked Mac.
const MAC_REST = SAVED.filter((n) => !NEAR.includes(n));

function Trigger({ open }: { open?: boolean }) {
  return (
    <Button
      variant="ghost"
      size="xs"
      aria-label="Use a saved secret"
      className={`h-6 gap-1 rounded-md px-1.5 text-muted-foreground ${open ? "bg-accent text-accent-foreground" : ""}`}
    >
      <KeyIcon className="size-3.5" aria-hidden />
      <ChevronDown className="size-3" aria-hidden />
    </Button>
  );
}

function Asker() {
  return (
    <p className="flex items-center gap-1.5 text-sm leading-5 text-muted-foreground">
      <NewBotIcon className="size-4" />
      Wire image fills
      <ServersIcon className="size-3" />
    </p>
  );
}

function Open({ locked, asker }: { locked?: boolean; asker?: boolean }) {
  const mac = (name: string) => ({ name, machine: "Mac", locked });
  return (
    <div className="relative min-h-[500px]">
      <Card life={`Kept out of chat and logs. Saved on ${VPS}.`} asker={asker ? <Asker /> : undefined}>
        <div className="flex min-w-0 items-center gap-2">
          <PasteInput placeholder="Paste the value, or pick a saved one" trailing={<Trigger open />} />
          <ShareButton />
        </div>
        <PasteOptions machine={VPS} />
      </Card>
      <div className={`absolute right-[101px] ${asker ? "top-[142px]" : "top-[114px]"}`}>
        <VaultMenu
          count={HERE.length + SAVED.length}
          likely={NEAR.map(mac)}
          rest={[...HERE.map((name) => ({ name })), ...MAC_REST.map(mac)]}
        />
      </div>
    </div>
  );
}

export default function OtherMachine() {
  return (
    <Board
      title="D on another machine"
      note={`A task on ${VPS} asks for MIRROR_AI_GATEWAY_KEY; VERCEL_AI_GATEWAY lives on the Mac. Today that card looks only in ${VPS}'s vault, and offers the Mac's only when the Mac holds the exact name (Use from Mac). Here the menu lists every machine the app reaches: the card's own first and unmarked, the rest marked with their machine. A pick from the Mac is sealed on the Mac to ${VPS}'s key, as Use from is today, and sent under the asked name.`}
    >
      <Shot caption={`A task on ${VPS}: the Mac's saved ones in the menu`}>
        <Open />
      </Shot>
      <Shot caption="Picked VERCEL_AI_GATEWAY from the Mac">
        <Card life="Kept out of chat and logs. Deleted in 24 hours.">
          <div className="flex flex-col gap-2">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <div className="flex min-w-0 gap-0.5">
                <Button size="sm" className="h-8 min-w-0 rounded-r-none">
                  <LaptopIcon className="size-4" />
                  <span className="truncate">Use VERCEL_AI_GATEWAY from Mac</span>
                </Button>
                <Button aria-label="Pick another saved secret" size="icon-sm" className="size-8 rounded-l-none">
                  <ChevronDown />
                </Button>
              </div>
              <Button variant="ghost" size="sm" className="h-8 shrink-0 text-sm">
                Paste a new one
              </Button>
            </div>
            <p className="text-sm leading-5 text-muted-foreground">
              Sent as <span className="font-mono text-foreground">{ASKED}</span>, sealed on the Mac for {VPS}.
            </p>
          </div>
          <AutoOnly />
        </Card>
      </Shot>
      <Shot caption={`A bot's chat, its task on ${VPS}, the Mac's vault locked`}>
        <Open locked asker />
      </Shot>
    </Board>
  );
}
