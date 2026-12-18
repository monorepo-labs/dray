import { KeyIcon } from "@/components/DrayIcons";
import { ChevronDown, EyeOff, Lock, MoreHorizontal, Plus } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";

import { NewPassphrase, UnlockVaultForm } from "@/components/chat/VaultUnlock";
import { passphraseProblem, useVault } from "@/lib/serverVault";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import SettingsHeaderAction from "@/components/settings/headerAction";
import { NewBotIcon } from "@/components/icons/SidebarIcons";
import { CardRow, IconTile, IconToggle, Note, Notes, SettingsCard } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { serverName, useServers } from "@/lib/servers";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";
import { MASKED_INPUT_TYPE } from "@/lib/utils";

type SecretSummary = { name: string; modified: string; always?: boolean };

const NAME = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

/// Saved secrets on one machine at a time, picked at the top. A value is
/// written here and never read back: the server answers names alone. Agents
/// ask for new ones with a card in chat, and Save to Vault there lands one here.
export default function SecretsSettings() {
  const remotes = useServers().filter((s) => !s.cloud && s.status === "connected");
  const machines: ServerId[] = [LOCAL, ...remotes.map((s) => s.id)];
  const [picked, setPicked] = useState<ServerId>(LOCAL);
  // A machine that went away takes the pick back to this one.
  const server = machines.includes(picked) ? picked : LOCAL;
  return <Machine key={server} server={server} machines={machines} onPick={setPicked} />;
}

function Machine({ server, machines, onPick }: { server: ServerId; machines: ServerId[]; onPick: (s: ServerId) => void }) {
  const [secrets, setSecrets] = useState<SecretSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The dialog open: `{}` adds, a secret replaces that one.
  const [editing, setEditing] = useState<{ secret?: SecretSummary } | null>(null);
  const vault = useVault(server);
  // A locked vault refuses a save, and its Unlock form sits behind the dialog.
  const locked = vault?.state === "locked";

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

  return (
    <>
      <SettingsHeaderAction>
        <div className="ml-auto flex items-center gap-2">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="outline" size="sm" className="max-w-64 pr-2">
              <span className="truncate">{serverName(server)}</span>
              <ChevronDown className="text-muted-foreground" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            <DropdownMenuRadioGroup value={server} onValueChange={(v) => onPick(v as ServerId)}>
              {machines.map((m) => (
                <DropdownMenuRadioItem key={m} value={m}>
                  {serverName(m)}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        <Button variant="secondary" size="sm" disabled={locked} onClick={() => setEditing({})}>
          <Plus />
          Add secret
        </Button>
        </div>
      </SettingsHeaderAction>
      {vault?.state === "locked" && (
        <SettingsCard>
          <CardRow
            icon={<IconTile><Lock /></IconTile>}
            title="Vault locked"
            below={<UnlockVaultForm server={server} className="max-w-sm" />}
          />
        </SettingsCard>
      )}
      {error ? (
        <p className="px-1 text-ui text-destructive">{error}</p>
      ) : secrets === null ? null : (
        <SettingsCard>
          {secrets.length === 0 ? (
            <CardRow icon={<IconTile dim><KeyIcon /></IconTile>} title="None saved yet" dim />
          ) : (
            secrets.map((s) => <SecretRow key={s.name} server={server} secret={s} locked={locked} onReplace={() => setEditing({ secret: s })} />)
          )}
        </SettingsCard>
      )}
      <Notes>
        <Note icon={<NewBotIcon />}>Switched on, agents use a secret without asking</Note>
        <Note icon={<EyeOff />}>Saved on each machine. Values can't be read back</Note>
      </Notes>
      {editing && (
        <SecretDialog server={server} secret={editing.secret} saved={secrets ?? []} onClose={() => setEditing(null)} />
      )}
    </>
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
    <CardRow
      icon={<IconTile><KeyIcon /></IconTile>}
      title={<span className="font-mono text-code">{secret.name}</span>}
      detail={error ? <span className="text-destructive">{error}</span> : `Saved ${when(secret.modified)}`}
    >
        {mode === "delete" ? (
          <CancelOrConfirm verb="Delete" busy={busy} autoFocus onCancel={() => setMode("idle")} onConfirm={remove} />
        ) : (
          <>
            <IconToggle
              size="icon-sm"
              on={!!secret.always}
              tip="Let agents use it without asking"
              icon={<NewBotIcon />}
              onPress={() => setAuto(!secret.always)}
            />
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon-sm" aria-label={`${secret.name} options`}>
                  <MoreHorizontal className="size-3.5" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-36">
                <DropdownMenuItem disabled={locked} onSelect={onReplace}>
                  Replace
                </DropdownMenuItem>
                <DropdownMenuItem variant="destructive" onSelect={() => setMode("delete")}>
                  Delete
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        )}
    </CardRow>
  );
}

/// Adds a secret, or replaces `secret`'s value with its name fixed. The value
/// is read off the field at save and never held in state. Auto is set after
/// the value lands, since the server only takes it for a saved name.
export function SecretDialog({
  server,
  secret,
  saved,
  onClose,
}: {
  server: ServerId;
  secret?: SecretSummary;
  saved: SecretSummary[];
  onClose: () => void;
}) {
  const replacing = secret !== undefined;
  const [newName, setNewName] = useState("");
  const [filled, setFilled] = useState(false);
  const [auto, setAuto] = useState(!!secret?.always);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const valueRef = useRef<HTMLInputElement>(null);
  const name = secret?.name ?? newName.trim();
  const nameOk = NAME.test(name);
  // Adding under a saved name overwrites it, which the reader should know.
  const existing = saved.find((s) => s.name === name);
  // A server vault's first save sets its passphrase.
  const needsPassphrase = useVault(server)?.state === "no_passphrase";
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const passReady = !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const value = valueRef.current?.value.trim() ?? "";
    if (!nameOk || !value || busy || !passReady) return;
    setBusy(true);
    setError(null);
    try {
      await invoke("save_secret", { name, value, passphrase: needsPassphrase ? newPass.passphrase : null }, server);
      if (valueRef.current) valueRef.current.value = "";
      if (auto !== !!existing?.always) await invoke("set_secret_always", { name, on: auto }, server);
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
        // Radix focuses the first field, which on Replace is the fixed name.
        onOpenAutoFocus={(e) => {
          if (!replacing) return;
          e.preventDefault();
          valueRef.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{replacing ? "Replace secret" : "Add secret"}</DialogTitle>
          <DialogDescription>
            Saved on {server === LOCAL ? "this machine" : serverName(server)}. Its value can't be read back.
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} autoComplete="off" className="flex flex-col gap-3">
          <Field
            label="Name"
            hint={
              !replacing && newName.trim() !== "" && !nameOk
                ? "Letters, digits and _, like GITHUB_TOKEN."
                : !replacing && existing
                  ? `${name} is saved already; this replaces it.`
                  : undefined
            }
          >
            <Input
              autoFocus={!replacing}
              readOnly={replacing}
              tabIndex={replacing ? -1 : undefined}
              placeholder="GITHUB_TOKEN"
              className="font-mono read-only:text-muted-foreground"
              value={secret?.name ?? newName}
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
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
              disabled={busy}
              onChange={(e) => setFilled(e.currentTarget.value.trim() !== "")}
            />
          </Field>
          <label className="flex items-center gap-2 text-ui text-muted-foreground">
            <Switch checked={auto} onCheckedChange={setAuto} disabled={busy} />
            Let agents use it without asking you
          </label>
          {needsPassphrase && <NewPassphrase value={newPass} onChange={setNewPass} disabled={busy} />}
          {error && <p className="text-ui text-destructive">{error}</p>}
          <div className="flex justify-end gap-2">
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

/// A labelled field, as Settings' server dialogs lay them out.
function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="text-ui font-medium">{label}</span>
      {children}
      {hint && <span className="text-ui text-muted-foreground">{hint}</span>}
    </label>
  );
}

function when(iso: string): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  return at.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}
