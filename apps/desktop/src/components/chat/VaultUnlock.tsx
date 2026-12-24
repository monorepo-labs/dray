import { LockClosedIcon, LockOpenIcon } from "@heroicons/react/16/solid";
import { useEffect, useRef, useState, type ComponentProps, type FormEvent } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { noteWait, passphraseProblem, unlockVault, useVault, useVaultWait } from "@/lib/serverVault";
import { keepCaret } from "@/lib/secretKeys";
import { serverName } from "@/lib/servers";
import { LOCAL, serverOfSession, type ServerId } from "@/lib/transport";
import { cn, MASKED_INPUT_TYPE } from "@/lib/utils";
import { tooManyTries } from "@/lib/vaultWait";

/// A passphrase field: masked text rather than a password field where the
/// engine allows, so no password manager offers to save it.
export function PassphraseInput({ className, ...props }: ComponentProps<typeof Input>) {
  return (
    <Input
      type={MASKED_INPUT_TYPE}
      data-secret-field
      autoComplete="off"
      autoCorrect="off"
      autoCapitalize="off"
      spellCheck={false}
      data-1p-ignore
      data-lpignore="true"
      data-bwignore
      data-form-type="other"
      className={cn("h-8 rounded-lg px-2.5 text-sm [-webkit-text-security:disc] md:text-sm", className)}
      {...props}
    />
  );
}

/// The two fields a first passphrase takes, for a save on a vault with none.
export function NewPassphrase({
  value,
  onChange,
  busy,
}: {
  value: { passphrase: string; repeat: string };
  onChange: (next: { passphrase: string; repeat: string }) => void;
  busy?: boolean;
}) {
  const differs = value.repeat !== "" && value.passphrase !== value.repeat;
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <PassphraseInput
        aria-label="Vault passphrase"
        placeholder="Vault passphrase"
        value={value.passphrase}
        busy={busy}
        onChange={(e) => onChange({ ...value, passphrase: e.currentTarget.value })}
      />
      <PassphraseInput
        aria-label="Repeat passphrase"
        placeholder="Repeat passphrase"
        value={value.repeat}
        busy={busy}
        aria-invalid={differs || undefined}
        onChange={(e) => onChange({ ...value, repeat: e.currentTarget.value })}
      />
    </div>
  );
}

/// The fields and button that unlock `server`'s vault, or set its first
/// passphrase where it has none. The card and a server's row both draw it.
/// A vault kept by the OS keystore takes no passphrase: its button asks the
/// keystore again, or waits on the prompt still open from the last ask.
export function UnlockVaultForm({
  server,
  autoFocus = false,
  className,
}: {
  server: ServerId;
  autoFocus?: boolean;
  className?: string;
}) {
  const vault = useVault(server);
  const setting = vault?.state === "no_passphrase";
  const keystore = vault != null && vault.keeper !== "passphrase";
  const [fields, setFields] = useState({ passphrase: "", repeat: "" });
  const [sending, setSending] = useState(false);
  const [failed, setError] = useState<string | null>(null);
  const wait = useVaultWait(server);
  const error = wait > 0 ? tooManyTries(wait) : failed;
  const first = useRef<HTMLInputElement>(null);
  const inFlight = useRef(false);

  useEffect(() => {
    if (autoFocus && !setting) first.current?.focus({ preventScroll: true });
  }, [autoFocus, setting]);

  const ready = keystore ? true : setting ? passphraseProblem(fields.passphrase, fields.repeat) === null : wait === 0 && fields.passphrase !== "";
  const onSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!ready || inFlight.current) return;
    keepCaret(e.currentTarget);
    inFlight.current = true;
    setSending(true);
    setError(null);
    try {
      await unlockVault(server, keystore ? "" : fields.passphrase);
      setFields({ passphrase: "", repeat: "" });
    } catch (e) {
      if (!noteWait(server, e)) setError(String(e));
    } finally {
      setSending(false);
      inFlight.current = false;
    }
  };

  const button = (
    <Button type="submit" size="sm" className={cn("h-8 shrink-0", wait === 0 && "disabled:opacity-100")} disabled={sending || !ready}>
      <LockOpenIcon className="size-4" aria-hidden />
      {setting ? (sending ? "Setting…" : "Set passphrase") : sending ? "Unlocking…" : "Unlock"}
    </Button>
  );
  return (
    <form onSubmit={(e) => void onSubmit(e)} autoComplete="off" className={cn("flex min-w-0 flex-col gap-2", className)}>
      {keystore ? (
        <div className="flex">{button}</div>
      ) : setting ? (
        <>
          <NewPassphrase value={fields} onChange={setFields} busy={sending} />
          <div className="flex items-center justify-between gap-2">
            <span className="text-ui text-muted-foreground">
              {fields.repeat !== "" && passphraseProblem(fields.passphrase, fields.repeat)}
            </span>
            {button}
          </div>
        </>
      ) : (
        <div className="flex min-w-0 items-center gap-2">
          <PassphraseInput
            ref={first}
            aria-label="Vault passphrase"
            placeholder="Vault passphrase"
            value={fields.passphrase}
            busy={sending}
            aria-invalid={error !== null || undefined}
            onChange={(e) => setFields({ passphrase: e.currentTarget.value, repeat: "" })}
          />
          {button}
        </div>
      )}
      {error && (
        <p role="alert" className="text-ui text-destructive wrap-anywhere">
          {error}
        </p>
      )}
    </form>
  );
}

/// An agent asked for a secret while its machine's vault was locked. The card
/// asks for the passphrase; unlocking closes it and the ask goes ahead.
export default function VaultUnlockCard({
  sessionId,
  names = [],
  autoFocus = true,
}: {
  sessionId: string;
  names?: string[];
  autoFocus?: boolean;
}) {
  const server = serverOfSession(sessionId);
  const vault = useVault(server);
  const title = vault?.state === "no_passphrase" ? "Set vault passphrase" : "Unlock vault";
  // The secret card's shell: same corners, inset, fill and ring.
  return (
    <div
      data-vault-card
      className="flex w-full max-w-lg flex-col gap-4 self-start rounded-[18px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[13px] pb-[15px] shadow-[var(--shadow-raised-card,var(--shadow-card))]"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <div className="flex min-w-0 items-center gap-2">
          <LockClosedIcon className="size-4 shrink-0" aria-hidden />
          <p className="min-w-0 flex-1 truncate text-sm leading-5 font-medium">{title}</p>
          {server !== LOCAL && <span className="shrink-0 truncate text-sm leading-5 text-muted-foreground">{serverName(server)}</span>}
        </div>
        {names.length > 0 && <p className="text-sm leading-5 text-muted-foreground wrap-anywhere">{names.join(", ")}</p>}
      </div>
      <UnlockVaultForm server={server} autoFocus={autoFocus} />
    </div>
  );
}
