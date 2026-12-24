import { ChevronDown } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ComponentProps, type FormEvent, type ReactNode } from "react";

import { PassphraseInput } from "@/components/chat/VaultUnlock";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input, inputClassName } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { passphraseProblem, useVault } from "@/lib/serverVault";
import { keepCaret } from "@/lib/secretKeys";
import { invoke, listen, type ServerId } from "@/lib/transport";
import { cn, MASKED_INPUT_TYPE } from "@/lib/utils";

export type SecretSummary = { name: string; modified: string; always?: boolean };

/// A machine Settings › Vault lists: This Mac or a connected server.
export type VaultMachine = { id: ServerId; name: string; icon: ReactNode };

const NAME = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

/// `server`'s saved secrets, re-read whenever it says they changed. Names
/// list while its vault is locked; values never come back.
export function useSecrets(server: ServerId): { secrets: SecretSummary[] | null; error: string | null } {
  const [secrets, setSecrets] = useState<SecretSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const read = useCallback(() => {
    invoke<SecretSummary[]>("list_secrets", {}, server)
      .then((list) => {
        setSecrets(list);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, [server]);
  useEffect(() => {
    let live = true;
    let off: (() => void) | undefined;
    void listen("secrets_changed", ({ server: from }) => {
      if (from === server) read();
    }).then((unlisten) => {
      if (!live) return unlisten();
      off = unlisten;
    });
    read();
    return () => {
      live = false;
      off?.();
    };
  }, [server, read]);
  return { secrets, error };
}

/// The frames' lock: a solid body, the shackle lifted off its right post when open.
export function LockGlyph({ open = false, className }: { open?: boolean; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={className}>
      <path d={open ? "M7 10V7a5 5 0 0 1 9.7-1.7" : "M7 10V7a5 5 0 0 1 10 0v3"} fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap={open ? "round" : undefined} />
      <rect x="4" y="10" width="16" height="12" rx="3" />
    </svg>
  );
}

/// A passphrase field with the lock drawn inside it, which leads each
/// passphrase row in the frames.
export function LockedPassphraseInput({ className, ...props }: ComponentProps<typeof PassphraseInput>) {
  return (
    <span className={cn("relative flex min-w-0 flex-1", className)}>
      <LockGlyph className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
      <PassphraseInput className="pl-8" {...props} />
    </span>
  );
}

/// Adds a secret on the picked machine, or replaces `secret`'s value with its
/// name and machine fixed. The value is read off the field at save and never
/// held in state. Auto is set after the value lands, since the server only
/// takes it for a saved name.
export function SecretDialog({
  server,
  machines,
  secret,
  onClose,
}: {
  /// The machine it opens on.
  server: ServerId;
  /// Where Add may save; no picker without them.
  machines?: VaultMachine[];
  secret?: SecretSummary;
  onClose: () => void;
}) {
  const replacing = secret !== undefined;
  const [picked, setPicked] = useState(server);
  const { secrets: saved } = useSecrets(picked);
  const [newName, setNewName] = useState("");
  const [filled, setFilled] = useState(false);
  const [auto, setAuto] = useState(!!secret?.always);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const valueRef = useRef<HTMLInputElement>(null);
  const name = secret?.name ?? newName.trim();
  const nameOk = NAME.test(name);
  const existing = saved?.find((s) => s.name === name);
  // A passphrase vault's first save sets its passphrase.
  const needsPassphrase = useVault(picked)?.state === "no_passphrase";
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const passReady = !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null;
  const differs = newPass.repeat !== "" && newPass.passphrase !== newPass.repeat;

  const submit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const value = valueRef.current?.value.trim() ?? "";
    if (!nameOk || !value || busy || !passReady) return;
    keepCaret(e.currentTarget);
    setBusy(true);
    setError(null);
    try {
      await invoke("save_secret", { name, value, passphrase: needsPassphrase ? newPass.passphrase : null }, picked);
      if (valueRef.current) valueRef.current.value = "";
      if (auto !== !!existing?.always) await invoke("set_secret_always", { name, on: auto }, picked);
      onClose();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent
        className="grid-cols-[minmax(0,1fr)]"
        showClose={false}
        aria-describedby={undefined}
        // Radix focuses the first control: the machine picker on Add, the
        // fixed name on Replace. The frames start on the field to type in.
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          (replacing ? valueRef : nameRef).current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{replacing ? "Replace secret" : "Add secret"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} autoComplete="off" className="flex flex-col gap-3">
          {!replacing && machines && machines.length > 0 && (
            <Field label="Machine">
              <MachinePicker machines={machines} value={picked} onPick={setPicked} disabled={busy} />
            </Field>
          )}
          <Field label="Name">
            <Input
              ref={nameRef}
              readOnly={replacing}
              tabIndex={replacing ? -1 : undefined}
              placeholder="GITHUB_TOKEN"
              className="read-only:bg-muted read-only:text-muted-foreground"
              value={secret?.name ?? newName}
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              disabled={busy}
              onChange={(e) => setNewName(e.currentTarget.value)}
              aria-invalid={(!replacing && newName.trim() !== "" && !nameOk) || undefined}
            />
          </Field>
          <Field label="Value">
            <Input
              ref={valueRef}
              // Masked text rather than a password field, so no password
              // manager offers to save it or fill it in.
              type={MASKED_INPUT_TYPE}
              data-secret-field
              name={`dray-secret-${secret?.name ?? "new"}`}
              placeholder="Paste the value"
              className="[-webkit-text-security:disc]"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              data-1p-ignore
              data-lpignore="true"
              data-bwignore
              data-form-type="other"
              busy={busy}
              onChange={(e) => setFilled(e.currentTarget.value.trim() !== "")}
            />
          </Field>
          <label className="flex items-center gap-2 text-ui text-muted-foreground">
            <Switch checked={auto} onCheckedChange={setAuto} disabled={busy} />
            Agents use it without asking
          </label>
          {needsPassphrase && (
            <div role="group" aria-label="Vault passphrase" className="flex flex-col gap-1.5 pt-1">
              <span className="text-ui font-medium">Vault passphrase</span>
              <div className="flex gap-2">
                <LockedPassphraseInput
                  aria-label="Vault passphrase"
                  value={newPass.passphrase}
                  busy={busy}
                  onChange={(e) => setNewPass({ ...newPass, passphrase: e.currentTarget.value })}
                />
                <PassphraseInput
                  aria-label="Repeat passphrase"
                  placeholder="Repeat"
                  className="flex-1"
                  value={newPass.repeat}
                  busy={busy}
                  aria-invalid={differs || undefined}
                  onChange={(e) => setNewPass({ ...newPass, repeat: e.currentTarget.value })}
                />
              </div>
            </div>
          )}
          {error && <p className="text-ui text-destructive wrap-anywhere">{error}</p>}
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" variant="ghost" onClick={onClose} disabled={busy}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !filled || !nameOk || !passReady}>
              {busy ? "Saving…" : replacing ? "Replace" : "Save"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/// The Machine field: a field-shaped menu of every machine, a locked one
/// shown with its lock and out of reach, since it refuses a save.
function MachinePicker({
  machines,
  value,
  onPick,
  disabled,
}: {
  machines: VaultMachine[];
  value: ServerId;
  onPick: (id: ServerId) => void;
  disabled?: boolean;
}) {
  const current = machines.find((m) => m.id === value) ?? machines[0];
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          disabled={disabled}
          className={cn(inputClassName, "flex cursor-pointer items-center gap-2 text-left [&>svg]:size-3.5 [&>svg]:shrink-0")}
        >
          {current.icon}
          <span className="min-w-0 flex-1 truncate">{current.name}</span>
          <ChevronDown aria-hidden className="text-muted-foreground" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        <DropdownMenuRadioGroup value={current.id} onValueChange={(v) => onPick(v as ServerId)}>
          {machines.map((m) => (
            <MachineItem key={m.id} machine={m} />
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function MachineItem({ machine }: { machine: VaultMachine }) {
  const locked = useVault(machine.id)?.state === "locked";
  return (
    <DropdownMenuRadioItem value={machine.id} disabled={locked}>
      {machine.icon}
      <span className="min-w-0 flex-1 truncate">{machine.name}</span>
      {locked && <LockGlyph className="text-muted-foreground" />}
    </DropdownMenuRadioItem>
  );
}

/// A labelled field, as Settings' server dialogs lay them out.
function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="text-ui font-medium">{label}</span>
      {children}
    </label>
  );
}
