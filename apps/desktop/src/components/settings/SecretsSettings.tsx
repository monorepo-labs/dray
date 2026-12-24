import { KeyIcon } from "@heroicons/react/16/solid";
import { MoreHorizontal, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";

import { PassphraseInput } from "@/components/chat/VaultUnlock";
import { NewBotIcon } from "@/components/icons/SidebarIcons";
import MachineIcon from "@/components/MachineIcon";
import {
  LockedPassphraseInput,
  LockGlyph,
  SecretDialog,
  useSecrets,
  type SecretSummary,
  type VaultMachine,
} from "@/components/settings/SecretDialog";
import SettingsHeaderAction from "@/components/settings/headerAction";
import { CardRow, IconTile, IconToggle, SettingsCard } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import {
  changeVaultPassphrase,
  lockVault,
  noteWait,
  passphraseProblem,
  resetVault,
  unlockVault,
  useVault,
  useVaultWait,
} from "@/lib/serverVault";
import { keepCaret } from "@/lib/secretKeys";
import { serverName, useServers } from "@/lib/servers";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import { tooManyTries } from "@/lib/vaultWait";
import type { VaultStatus } from "@/types/events";

export { SecretDialog } from "@/components/settings/SecretDialog";

/// Every machine's vault, one card each with its secrets under it (Paper's
/// "Vault cards" V1–V12). A value is written here and never read back: the
/// server answers names alone. Agents ask for new ones with a card in chat.
export default function SecretsSettings() {
  const remotes = useServers().filter((s) => !s.cloud && s.status === "connected");
  const machines: VaultMachine[] = [
    { id: LOCAL, name: serverName(LOCAL), icon: <MachineIcon server={LOCAL} /> },
    ...remotes.map((s) => ({ id: s.id, name: s.name, icon: <MachineIcon server={s.id} /> })),
  ];
  // The dialog open: `{}` adds, a secret replaces that one on its machine.
  const [editing, setEditing] = useState<{ server?: ServerId; secret?: SecretSummary } | null>(null);
  // Each card says whether its vault is locked: a locked one refuses a save,
  // so Add opens on the first that takes one.
  const [locked, setLocked] = useState<ReadonlySet<ServerId>>(new Set());
  const onLocked = useCallback((id: ServerId, on: boolean) => {
    setLocked((old) => {
      if (old.has(id) === on) return old;
      const next = new Set(old);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);
  const firstSavable = machines.find((m) => !locked.has(m.id))?.id ?? null;
  return (
    <>
      <SettingsHeaderAction>
        <Button variant="secondary" size="sm" className="ml-auto" disabled={firstSavable === null} onClick={() => setEditing({})}>
          <Plus />
          Add secret
        </Button>
      </SettingsHeaderAction>
      <div className="flex flex-col gap-3">
        {machines.map((m) => (
          <MachineCard key={m.id} machine={m} onLocked={onLocked} onReplace={(secret) => setEditing({ server: m.id, secret })} />
        ))}
      </div>
      {editing && (
        <SecretDialog
          server={editing.server ?? firstSavable ?? LOCAL}
          machines={editing.secret ? undefined : machines}
          secret={editing.secret}
          onClose={() => setEditing(null)}
        />
      )}
    </>
  );
}

type Mode = "idle" | "unlock" | "set" | "change" | "reset";

function MachineCard({
  machine,
  onLocked,
  onReplace,
}: {
  machine: VaultMachine;
  onLocked: (id: ServerId, locked: boolean) => void;
  onReplace: (secret: SecretSummary) => void;
}) {
  const server = machine.id;
  const vault = useVault(server);
  useEffect(() => onLocked(server, vault?.state === "locked"), [server, vault?.state, onLocked]);
  const { secrets, error: listError } = useSecrets(server);
  const [mode, setMode] = useState<Mode>("idle");
  const [busy, setBusy] = useState(false);
  const [failed, setError] = useState<string | null>(null);
  const wait = useVaultWait(server);
  const error = wait > 0 && (mode === "unlock" || mode === "change") ? tooManyTries(wait) : failed;
  const state = vault?.state;
  const passphrase = vault?.keeper === "passphrase";
  const count = secrets?.length ?? 0;

  const run = async (act: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await act();
      setMode("idle");
    } catch (e) {
      if (!noteWait(server, e)) setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const open = (next: Mode) => {
    setError(null);
    setMode(next);
  };

  // A keystore vault has no passphrase to type: Unlock asks the keystore again.
  const unlockButton = (
    <Button
      variant="outline"
      size="sm"
      disabled={busy}
      onClick={() => (passphrase ? open("unlock") : void run(() => unlockVault(server, "")))}
    >
      <LockGlyph open />
      Unlock
    </Button>
  );
  const action =
    mode === "unlock" || mode === "set" || mode === "change" ? (
      <Button variant="ghost" size="sm" className="text-muted-foreground" onClick={() => open("idle")}>
        Cancel
      </Button>
    ) : state === "locked" ? (
      unlockButton
    ) : state === "no_passphrase" ? (
      <Button variant="outline" size="sm" onClick={() => open("set")}>
        Set passphrase
      </Button>
    ) : null;

  const canLock = passphrase && state === "open";
  const canReset = state != null && (state !== "no_passphrase" || count > 0);
  const menu = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-sm" disabled={!canLock && !canReset} aria-label={`${machine.name} options`}>
          <MoreHorizontal />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        {canLock && (
          <>
            <DropdownMenuItem onSelect={() => open("change")}>
              <KeyIcon className="size-3.5" />
              Change passphrase
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void run(() => lockVault(server))}>
              <LockGlyph className="size-3.5" />
              Lock
            </DropdownMenuItem>
          </>
        )}
        {canReset && (
          <DropdownMenuItem variant="destructive" onSelect={() => open("reset")}>
            <Trash2 className="size-3.5" />
            Reset vault
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const detail =
    mode === "reset" && count > 0 ? (
      <span className="text-destructive">{count === 1 ? "1 secret deleted" : `${count} secrets deleted`}</span>
    ) : listError ? (
      <span className="text-destructive">{listError}</span>
    ) : secrets === null ? null : count === 0 ? (
      "No secrets"
    ) : count === 1 ? (
      "1 secret"
    ) : (
      `${count} secrets`
    );

  const form =
    mode === "unlock" ? (
      <PassphraseForm
        fields={["Passphrase"]}
        verb="Unlock"
        icon={<LockGlyph open />}
        busy={busy}
        ready={([p]) => wait === 0 && p !== ""}
        onSubmit={([p]) => run(() => unlockVault(server, p))}
      />
    ) : mode === "set" ? (
      <PassphraseForm
        fields={["New passphrase", "Repeat"]}
        verb="Set"
        busy={busy}
        ready={([p, r]) => passphraseProblem(p, r) === null}
        onSubmit={([p]) => run(() => unlockVault(server, p))}
      />
    ) : mode === "change" ? (
      <PassphraseForm
        fields={["Current", "New", "Repeat"]}
        verb="Save"
        busy={busy}
        ready={([c, n, r]) => wait === 0 && c !== "" && passphraseProblem(n, r) === null}
        onSubmit={([c, n]) => run(() => changeVaultPassphrase(server, c, n))}
      />
    ) : null;

  return (
    <SettingsCard>
      <CardRow
        icon={<IconTile>{machine.icon}</IconTile>}
        title={machine.name}
        detail={detail}
        className={cn(form && "pb-3")}
        below={
          (form || error) && (
            <>
              {form}
              {error && (
                <p role="alert" className="text-ui text-destructive wrap-anywhere">
                  {error}
                </p>
              )}
            </>
          )
        }
      >
        <Controls>
          <LockState state={state} />
          {mode === "reset" ? (
            <KeepOrConfirm
              question="Reset vault?"
              verb="Reset"
              busy={busy}
              onKeep={() => open("idle")}
              onConfirm={() => void run(() => resetVault(server))}
            />
          ) : (
            <>
              {action}
              {menu}
            </>
          )}
        </Controls>
      </CardRow>
      {count > 0 && (
        <div className="flex flex-col py-1">
          {secrets!.map((s) => (
            <SecretRow key={s.name} server={server} secret={s} locked={state === "locked"} onReplace={() => onReplace(s)} />
          ))}
        </div>
      )}
    </SettingsCard>
  );
}

/// A row's controls, 12px apart as the frames space them; CardRow's own
/// wrapper sets 8.
function Controls({ children }: { children: ReactNode }) {
  return <div className="flex items-center gap-3">{children}</div>;
}

const LOCK_TIPS = { open: "Unlocked", locked: "Locked", no_passphrase: "No passphrase" } as const;

/// The vault's state as a glyph: open, shut, or a dashed lock for a vault
/// with no passphrase yet. A server too old for a vault draws none.
function LockState({ state }: { state: VaultStatus["state"] | null | undefined }) {
  if (!state) return null;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span
          role="img"
          aria-label={LOCK_TIPS[state]}
          className={cn(
            "flex size-7 items-center justify-center [&>svg]:size-4",
            state === "open" && "text-muted-foreground",
            state === "locked" && "text-foreground",
            state === "no_passphrase" && "text-muted-foreground/50",
          )}
        >
          {state === "no_passphrase" ? <DashedLock /> : <LockGlyph open={state === "open"} />}
        </span>
      </TooltipTrigger>
      <TooltipContent side="top">{LOCK_TIPS[state]}</TooltipContent>
    </Tooltip>
  );
}

/// No passphrase yet: the shackle over a dashed body, a lock not made yet.
function DashedLock() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" aria-hidden>
      <path d="M7 10V7a5 5 0 0 1 10 0v3" strokeWidth="2.4" />
      <rect x="5" y="11" width="14" height="10" rx="2.5" strokeWidth="2" strokeDasharray="3 2.5" />
    </svg>
  );
}

/// One inline passphrase row: the first field carries the lock, the verb
/// sits at the end. Values live here alone and go with the form.
function PassphraseForm({
  fields,
  verb,
  icon,
  busy,
  ready,
  onSubmit,
}: {
  fields: string[];
  verb: string;
  icon?: ReactNode;
  busy: boolean;
  ready: (values: string[]) => boolean;
  onSubmit: (values: string[]) => Promise<void>;
}) {
  const [values, setValues] = useState(() => fields.map(() => ""));
  const ok = ready(values);
  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!ok || busy) return;
    keepCaret(e.currentTarget);
    void onSubmit(values);
  };
  const set = (i: number, v: string) => setValues((old) => old.map((o, j) => (j === i ? v : o)));
  // The last two of a new passphrase must match; say so on the repeat alone.
  const repeat = fields.length - 1;
  const differs = fields.length > 1 && fields[repeat] === "Repeat" && values[repeat] !== "" && values[repeat] !== values[repeat - 1];
  return (
    <form onSubmit={submit} autoComplete="off" className="flex min-w-0 items-center gap-2">
      {fields.map((label, i) => {
        const props = {
          "aria-label": label,
          placeholder: label,
          value: values[i],
          busy,
          autoFocus: i === 0,
          onChange: (e: React.ChangeEvent<HTMLInputElement>) => set(i, e.currentTarget.value),
        };
        return i === 0 ? (
          <LockedPassphraseInput key={label} {...props} />
        ) : (
          <PassphraseInput key={label} className="flex-1" aria-invalid={(i === repeat && differs) || undefined} {...props} />
        );
      })}
      <Button type="submit" className="shrink-0" disabled={busy || !ok}>
        {icon}
        {verb}
      </Button>
    </form>
  );
}

/// A question asked in the row itself: Keep, then the destructive verb.
function KeepOrConfirm({
  question,
  verb,
  busy,
  onKeep,
  onConfirm,
}: {
  question: string;
  verb: string;
  busy: boolean;
  onKeep: () => void;
  onConfirm: () => void;
}) {
  return (
    <div className="flex items-center gap-2">
      <span className="text-ui text-muted-foreground">{question}</span>
      <Button variant="ghost" size="sm" autoFocus onClick={onKeep}>
        Keep
      </Button>
      <Button variant="destructive" size="sm" disabled={busy} onClick={onConfirm}>
        <Trash2 />
        {verb}
      </Button>
    </div>
  );
}

function SecretRow({
  server,
  secret,
  locked,
  onReplace,
}: {
  server: ServerId;
  secret: SecretSummary;
  locked: boolean;
  onReplace: () => void;
}) {
  const [mode, setMode] = useState<"idle" | "delete">("idle");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = () => {
    setBusy(true);
    invoke("delete_secret", { name: secret.name }, server).catch((e) => {
      setError(String(e));
      setBusy(false);
      setMode("idle");
    });
  };
  const setAuto = (on: boolean) =>
    void invoke("set_secret_always", { name: secret.name, on }, server).catch((e) => setError(String(e)));
  return (
    // pl-12 and CardRow's own pl-1 put the name under the machine's (52px).
    <CardRow
      className="pl-12"
      title={secret.name}
      dim={locked}
      detail={
        error ? (
          <span className="text-destructive">{error}</span>
        ) : (
          <span className={cn(locked && "text-muted-foreground/70")}>Saved {when(secret.modified)}</span>
        )
      }
    >
      {/* A locked vault still lists its names, with nothing to do to them. */}
      {!locked && (
        <Controls>
          {mode === "delete" ? (
            <KeepOrConfirm question="Delete secret?" verb="Delete" busy={busy} onKeep={() => setMode("idle")} onConfirm={remove} />
          ) : (
            <>
              <IconToggle
                size="icon-sm"
                on={!!secret.always}
                tip="Agents use it without asking"
                icon={<NewBotIcon />}
                onPress={() => setAuto(!secret.always)}
              />
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button variant="ghost" size="icon-sm" aria-label={`${secret.name} options`}>
                    <MoreHorizontal />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-44">
                  <DropdownMenuItem onSelect={onReplace}>
                    <RefreshCw className="size-3.5" />
                    Replace
                  </DropdownMenuItem>
                  <DropdownMenuItem variant="destructive" onSelect={() => setMode("delete")}>
                    <Trash2 className="size-3.5" />
                    Delete
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </>
          )}
        </Controls>
      )}
    </CardRow>
  );
}

function when(iso: string): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  return at.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}
