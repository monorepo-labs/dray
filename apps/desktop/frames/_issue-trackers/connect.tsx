import { useState, type ReactNode } from "react";
import { Copy, ExternalLink, Lock, ShieldAlert } from "lucide-react";

import { DownloadIcon } from "@/components/DrayIcons";
import { CardRow, IconTile, SettingsCard } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";

import type { Field, Tracker } from "./data";
import Mark from "./marks";

/// Who made a plugin and how many use it, as the marketplace's rows say it.
function Maker({ tracker }: { tracker: Tracker }) {
  return (
    <span className="flex items-center gap-3">
      <span>Plugin by {tracker.by}</span>
      <span className="flex items-center gap-1 [&>svg]:size-3.5" aria-label={`${tracker.installs} installs`}>
        <DownloadIcon />
        {tracker.installs}
      </span>
    </span>
  );
}

/// One tracker to connect, the same row on the first screen and in Settings.
export function TrackerRow({ tracker, onConnect, ready = false }: { tracker: Tracker; onConnect?: () => void; ready?: boolean }) {
  return (
    <CardRow
      icon={
        <IconTile>
          <Mark id={tracker.id} />
        </IconTile>
      }
      title={tracker.name}
      detail={tracker.by ? <Maker tracker={tracker} /> : tracker.needs}
    >
      <Button size="sm" variant="outline" onClick={onConnect} aria-label={`${ready ? "Use" : "Connect"} ${tracker.name}`}>
        {ready ? "Use" : "Connect"}
      </Button>
    </CardRow>
  );
}

export function TrackerCard({ trackers, ready = [], onConnect }: { trackers: Tracker[]; ready?: string[]; onConnect?: (t: Tracker) => void }) {
  return (
    <SettingsCard>
      {trackers.map((t) => (
        <TrackerRow key={t.id} tracker={t} ready={ready.includes(t.id)} onConnect={() => onConnect?.(t)} />
      ))}
    </SettingsCard>
  );
}

/// For a tracker nobody has made a plugin for: a prompt for the reader's own AI.
export function MakeYourOwn() {
  return (
    <p className="flex items-center gap-1 text-ui text-muted-foreground">
      Don't see yours? Your AI can make a plugin for it.
      <Button variant="ghost" size="sm">
        Copy prompt
        <Copy />
      </Button>
    </p>
  );
}

export type FormState = "idle" | "checking" | "refused";

/// What a tracker asks for, one field each, with a link to the page it is found on.
export function SignInForm({
  tracker,
  start = {},
  state = "idle",
  error,
  onCancel,
  onConnect,
}: {
  tracker: Tracker;
  start?: Record<string, string>;
  state?: FormState;
  error?: string;
  onCancel?: () => void;
  onConnect?: () => void;
}) {
  const [given, setGiven] = useState(start);
  const fields = tracker.fields ?? [];
  const missing = fields.some((f) => !given[f.id]?.trim());
  const checking = state === "checking";
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        onConnect?.();
      }}
    >
      {fields.map((field) => (
        <FieldRow
          key={field.id}
          field={field}
          waitsOn={field.after && !given[field.after]?.trim() ? fields.find((f) => f.id === field.after)?.label : undefined}
          value={given[field.id] ?? ""}
          disabled={checking}
          onChange={(value) => setGiven((g) => ({ ...g, [field.id]: value }))}
        />
      ))}
      {state === "refused" && <p className="text-ui text-destructive">{error}</p>}
      <div className="flex items-center gap-2">
        <p className="flex min-w-0 flex-1 items-center gap-1.5 text-xs text-muted-foreground">
          <Lock className="size-3 shrink-0" />
          Kept on this Mac
        </p>
        <Button type="button" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={missing || checking}>
          {checking && <Spinner />}
          {checking ? "Checking…" : "Connect"}
        </Button>
      </div>
    </form>
  );
}

function FieldRow({ field, waitsOn, value, disabled, onChange }: { field: Field; waitsOn?: string; value: string; disabled: boolean; onChange: (value: string) => void }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex h-5 items-center justify-between gap-3 text-ui">
        <span id={`f-${field.id}`}>{field.label}</span>
        {waitsOn ? (
          <span className="text-muted-foreground">Fill in {waitsOn} first</span>
        ) : (
          field.link && (
            <Button type="button" variant="ghost" size="xs" className="-mr-2 text-ui text-muted-foreground">
              Get it
              <ExternalLink />
            </Button>
          )
        )}
      </div>
      <Input
        aria-labelledby={`f-${field.id}`}
        type={field.secret ? "password" : "text"}
        autoComplete="off"
        spellCheck={false}
        placeholder={field.placeholder}
        value={value}
        disabled={disabled || !!waitsOn}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      {field.help && <p className="text-xs text-muted-foreground">{field.help}</p>}
    </div>
  );
}

/// Before a plugin's code runs: who made it, where it comes from.
export function AddPlugin({ tracker, onCancel, onAdd }: { tracker: Tracker; onCancel?: () => void; onAdd?: () => void }) {
  return (
    <div className="flex flex-col gap-4 text-ui">
      <div className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
        <span className="text-muted-foreground">By</span>
        <span>{tracker.by}</span>
        <span className="text-muted-foreground">Source</span>
        <a href="#source" className="flex items-center gap-1.5 justify-self-start underline-offset-2 hover:underline">
          {tracker.by}/dray-{tracker.id}
          <ExternalLink className="size-3 text-muted-foreground" />
        </a>
        <span className="text-muted-foreground">You'll need</span>
        <span>{tracker.needs.replace("Needs ", "").replace(/^./, (c) => c.toUpperCase())}</span>
      </div>
      <p className="flex items-start gap-2 rounded-lg bg-(--veil-raised) p-3 [&>svg]:mt-0.5 [&>svg]:size-3.5 [&>svg]:shrink-0">
        <ShieldAlert />
        {tracker.name} is a plugin. It runs code on this Mac, so add it only if you trust who made it.
      </p>
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button onClick={onAdd}>Add and continue</Button>
      </div>
    </div>
  );
}

function Title({ tracker }: { tracker: Tracker }) {
  return (
    <span className="flex items-center gap-2">
      <IconTile>
        <Mark id={tracker.id} />
      </IconTile>
      Connect {tracker.name}
    </span>
  );
}

/// The one place a tracker is signed in to, raised over whichever page asked.
/// A plugin shows who made it first.
export function ConnectDialog({
  tracker,
  step = "sign-in",
  onClose,
  ...form
}: {
  tracker: Tracker | null;
  step?: "add" | "sign-in";
  onClose?: () => void;
  start?: Record<string, string>;
  state?: FormState;
  error?: string;
}) {
  const [added, setAdded] = useState<string | null>(null);
  if (!tracker) return null;
  const adding = step === "add" && added !== tracker.id;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose?.()}>
      <DialogContent
        aria-describedby={undefined}
        // On the first field still empty, so a paste lands where it is wanted.
        onOpenAutoFocus={(e) => {
          const fields = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLInputElement>("[data-slot=input]")];
          const next = fields.find((f) => !f.value && !f.disabled);
          if (!next) return;
          e.preventDefault();
          next.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>
            <Title tracker={tracker} />
          </DialogTitle>
        </DialogHeader>
        {adding ? (
          <AddPlugin tracker={tracker} onCancel={onClose} onAdd={() => setAdded(tracker.id)} />
        ) : (
          <SignInForm tracker={tracker} onCancel={onClose} onConnect={onClose} {...form} />
        )}
      </DialogContent>
    </Dialog>
  );
}

/// The dialog's own look, laid flat on a board.
export function FlatDialog({ tracker, children }: { tracker: Tracker; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-4 rounded-xl border border-border bg-popover p-5 text-popover-foreground shadow-lg">
      <p className="text-ui font-medium">
        <Title tracker={tracker} />
      </p>
      {children}
    </div>
  );
}
