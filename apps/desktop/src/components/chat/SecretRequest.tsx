import { openUrl } from "@tauri-apps/plugin-opener";
import { KeyIcon, LockClosedIcon, ShieldCheckIcon } from "@heroicons/react/16/solid";
import { ArrowLeft, ChevronDown, ExternalLink, X } from "lucide-react";
import type { ComponentProps, ComponentType, SVGProps } from "react";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import BotAvatar from "@/components/BotAvatar";
import type { Party } from "@/components/chat/PartyChip";
import SecretPicker from "@/components/chat/SecretPicker";
import SignInRequest from "@/components/chat/SignInRequest";
import { useVaultPick, VaultMachinePicker } from "@/components/chat/VaultMachinePicker";
import { NewPassphrase } from "@/components/chat/VaultUnlock";
import { NewBotIcon } from "@/components/icons/SidebarIcons";
import MachineMark from "@/components/MachineMark";
import { IconToggle } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Input, inputClassName } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useSecretParties } from "@/hooks/useSecretParties";
import { seededAvatar } from "@/lib/botAvatar";
import { isModClick } from "@/lib/platform";
import { serverName } from "@/lib/servers";
import { passphraseProblem, useVault } from "@/lib/serverVault";
import { machineLabel, sealFrom, useElsewhere, useSavedElsewhere } from "@/lib/serverSecrets";
import { LOCAL, serverOfSession, type ServerId } from "@/lib/transport";
import { answerSecretCard } from "@/lib/heldAnswers";
import { cn, MASKED_INPUT_TYPE } from "@/lib/utils";
import type { SecretRequestedPayload } from "@/lib/transcript";
import type { SecretTask } from "@/types/events";

type Answer = "paste" | "saved" | "elsewhere" | "decline";

/// An agent asking for a token or password with `dray secret request`. The
/// value goes from this field to the server answering, which writes it to an
/// owner-only file and tells the agent the path; it never enters the
/// transcript, so nothing here keeps it in state or saves a draft of it.
///
/// Where the answering machine holds a saved one — by this name, picked for it
/// before, or near it — the card offers that in one click, every other saved
/// one a pick away; the agent gets it under the name it asked for.
export default function SecretRequest({
  sessionId,
  requestId,
  name,
  label,
  reason,
  url,
  savedNames = [],
  closest,
  task,
  autoFocus = true,
}: {
  sessionId: string;
  requestId: string;
  name: string;
  label?: string;
  reason: string;
  url?: string;
  savedNames?: string[];
  closest?: string;
  /// A bot's task on another machine asked; this machine is the bot's, and
  /// keeps the secrets its tasks use.
  task?: SecretTask;
  /// False in the crew column, where the caret belongs to another session.
  autoFocus?: boolean;
}) {
  const parties = useSecretParties();
  // Named only when the card is someone else's: in its own chat the asker is
  // the chat, so a row saying so is noise.
  const asker: Party | null = task ? { id: task.sessionId, title: task.title, machine: task.machine } : null;
  const [pasting, setPasting] = useState(!closest);
  const [pick, setPick] = useState(closest ?? savedNames[0] ?? name);
  const [picking, setPicking] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const [filled, setFilled] = useState(false);
  const [keep, setKeep] = useState(false);
  const [auto, setAuto] = useState(false);
  const [sending, setSending] = useState<Answer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const keepId = useId();
  const autoId = useId();
  // Enter and a click can both submit before a render.
  const inFlight = useRef(false);
  // Not saved here but saved on another machine the app reaches: offered first,
  // sealed there to the machine that asked — a relayed task's own machine.
  const elsewhere = useSavedElsewhere(name, serverOfSession(sessionId));
  const [chosePaste, setChosePaste] = useState(false);
  const offersElsewhere = !closest && elsewhere !== null;
  const fromElsewhere = offersElsewhere && !chosePaste;
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const vault = useVaultPick(sessionId, task);
  const hereUnset = useVault(serverOfSession(sessionId))?.state === "no_passphrase";
  // A first save on a server vault with no passphrase sets one in the same answer:
  // the picked machine's for a paste, this one's for a saved one read here.
  const needsPassphrase =
    !fromElsewhere && (pasting ? (keep || auto) && vault.noPassphrase : !task?.savedThere && hereUnset);
  const passReady = !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null;

  useEffect(() => {
    if (autoFocus && pasting && !fromElsewhere) inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus, pasting, fromElsewhere]);

  const send = async (answer: Answer) => {
    const value = answer === "paste" ? inputRef.current?.value.trim() ?? "" : null;
    if (inFlight.current || (answer === "paste" && !value)) return;
    if (answer !== "decline" && answer !== "elsewhere" && !passReady) return;
    inFlight.current = true;
    setSending(answer);
    setError(null);
    try {
      const card = { kind: "secret" as const, sessionId, requests: [{ requestId, name }] };
      if (answer === "elsewhere" && elsewhere) {
        const answers = [await sealFrom(sessionId, requestId, name, elsewhere)];
        await answerSecretCard("answer_secret_requests", { sessionId, answers }, card, false);
        return;
      }
      const reply = {
        requestId,
        value,
        keep: answer === "paste" && (keep || auto),
        keepOnTask: answer === "paste" && (keep || auto) && vault.onTask,
        useSaved: answer === "saved",
        always: answer !== "decline" && auto,
        from: answer === "saved" ? pick : null,
      };
      // The several-name command with one field: the one-name command's
      // arguments are fixed for phones that send them, and carry no machine pick.
      const passphrase = needsPassphrase && answer !== "decline" ? newPass.passphrase : null;
      await answerSecretCard("answer_secret_requests", { sessionId, answers: [reply], passphrase }, card, answer === "decline");
      if (inputRef.current) inputRef.current.value = "";
    } catch (e) {
      setError(String(e));
      setSending(null);
    } finally {
      inFlight.current = false;
    }
  };

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    void send(fromElsewhere ? "elsewhere" : pasting ? "paste" : "saved");
  };

  const busy = sending !== null;
  const decline = (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon-xs"
          aria-label="Decline"
          // Its 24px box rides the title's 20px line, centred on it.
          className="-my-0.5 shrink-0 rounded-lg text-muted-foreground"
          disabled={busy}
          onClick={() => void send("decline")}
        >
          <X className="size-3.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">Decline</TooltipContent>
    </Tooltip>
  );
  // Using it without asking keeps a pasted one, so this reads as on while that is.
  const keeps = keep || auto;
  // Yogesh's card (Paper): 18px corners, 14/16/16 inset less the 1px border, 24 between the two
  // halves. The fill and ring are the permission card's tokens, which is what
  // his dark values are, so light mode follows.
  return (
    <div className="flex w-full max-w-lg flex-col gap-2 self-start">
      <form
        onSubmit={onSubmit}
        autoComplete="off"
        data-secret-card
        className="flex w-full flex-col gap-[18px] rounded-[18px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[13px] pb-[15px] shadow-[var(--shadow-raised-card,var(--shadow-card))]"
      >
        <div className="flex flex-col gap-3">
          {asker && (
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={(e) => parties.open(asker, isModClick(e))}
                className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 text-sm leading-5 text-muted-foreground hover:text-foreground"
              >
                <BotAvatar still seed={asker.id} avatar={asker.avatar ?? seededAvatar(asker.id)} className="block size-4 shrink-0" />
                <span className="truncate">{asker.title}</span>
                {asker.machine && <MachineMark machine={asker.machine} />}
              </button>
              {decline}
            </div>
          )}
          <div className="flex min-w-0 flex-col gap-1.5">
            <div className="flex items-start gap-3">
              <div className="flex min-w-0 flex-1 items-start gap-1.5">
                <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
                <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">{label ?? name}</p>
              </div>
              {!asker && decline}
            </div>
            <p className="flex min-w-0 flex-wrap items-center gap-x-1 text-sm leading-5">
              <span className="text-muted-foreground">{reason}</span>
              {url && (
                // The system browser, never the session's: the agent can drive that one.
                <button
                  type="button"
                  onClick={() => void openUrl(url).catch(console.error)}
                  className="flex min-w-0 cursor-pointer items-center gap-1 underline-offset-4 hover:underline"
                >
                  <ExternalLink className="size-3 shrink-0" aria-hidden />
                  <span className="truncate">{hostOf(url)}</span>
                </button>
              )}
            </p>
          </div>
        </div>

        <div className="flex flex-col gap-3">
          {fromElsewhere && elsewhere ? (
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <Button type="submit" autoFocus={autoFocus} disabled={busy} size="sm" className="h-8 min-w-0">
                <KeyIcon className="size-4" />
                <span className="truncate">
                  {sending === "elsewhere" ? "Sending…" : `Use from ${machineLabel(elsewhere)}`}
                </span>
              </Button>
              <Button type="button" variant="ghost" size="sm" className="h-8 shrink-0 text-muted-foreground" disabled={busy} onClick={() => setChosePaste(true)}>
                Paste a new one
              </Button>
            </div>
          ) : pasting ? (
            <div className="flex min-w-0 items-center gap-2">
              {(closest || offersElsewhere) && (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={offersElsewhere ? `Use from ${machineLabel(elsewhere!)}` : "Use saved"}
                  className="-ml-2 shrink-0 text-muted-foreground"
                  disabled={busy}
                  onClick={() => (offersElsewhere ? setChosePaste(false) : setPasting(false))}
                >
                  <ArrowLeft />
                </Button>
              )}
              <Input
                ref={inputRef}
                // Masked text rather than a password field, so no password manager
                // offers to save it or fill it in.
                type={MASKED_INPUT_TYPE}
                name={`dray-secret-${requestId}`}
                aria-label={label ?? name}
                placeholder="Paste the value"
                className="h-8 rounded-lg px-2.5 font-mono text-sm leading-[18px] [-webkit-text-security:disc] placeholder:font-sans md:text-sm"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                data-1p-ignore
                data-lpignore="true"
                data-bwignore
                data-form-type="other"
                disabled={busy}
                aria-invalid={error !== null || undefined}
                onChange={(e) => setFilled(e.currentTarget.value.trim() !== "")}
              />
              <ShareButton type="submit" disabled={busy || !filled || !passReady}>
                {sending === "paste" ? "Sharing…" : "Share"}
              </ShareButton>
            </div>
          ) : (
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <div className="flex min-w-0 gap-0.5">
                <Button
                  type="submit"
                  autoFocus={autoFocus}
                  disabled={busy || !passReady}
                  size="sm"
                  className={cn("h-8 min-w-0", savedNames.length > 1 && "rounded-r-none")}
                >
                  <KeyIcon className="size-4" />
                  <span className="truncate">
                    Use saved <span className="font-mono">{pick}</span>
                  </span>
                </Button>
                {savedNames.length > 1 && (
                  <Button
                    type="button"
                    aria-label="Pick another saved secret"
                    disabled={busy}
                    size="icon-sm"
                    className="size-8 rounded-l-none"
                    onClick={() => setPicking(true)}
                  >
                    <ChevronDown />
                  </Button>
                )}
              </div>
              <Button type="button" variant="ghost" size="sm" className="h-8 shrink-0 text-muted-foreground" disabled={busy} onClick={() => setPasting(true)}>
                Paste a new one
              </Button>
            </div>
          )}

          {/* Nothing from another machine is kept here, so neither switch applies. */}
          {!fromElsewhere && (
            <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground">
              {pasting && (
                <div className="flex min-w-0 items-center gap-2">
                  <label htmlFor={keepId} className="flex shrink-0 items-center gap-2">
                    <Switch id={keepId} checked={keeps} onCheckedChange={setKeep} disabled={busy || auto} />
                    Save to Vault
                  </label>
                  {keeps && <VaultMachinePicker choices={vault.choices} current={vault.current} onPick={vault.pick} disabled={busy} />}
                </div>
              )}
              <label htmlFor={autoId} className="flex items-center gap-2">
                <Switch id={autoId} checked={auto} onCheckedChange={setAuto} disabled={busy} />
                Let agents use it without asking you
              </label>
            </div>
          )}

          {needsPassphrase && <NewPassphrase value={newPass} onChange={setNewPass} disabled={busy} />}

          {error && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {error}
            </p>
          )}
        </div>
      </form>
      {pasting && !fromElsewhere && (
        <p className="px-[15px] text-ui text-muted-foreground">{lifeLine(keeps, task, vault.current.label)}</p>
      )}
      {picking && (
        <SecretPicker
          names={savedNames}
          pick={pick}
          asked={name}
          machine={machineOf(sessionId)}
          onPick={setPick}
          onClose={() => setPicking(false)}
        />
      )}
    </div>
  );
}

/// Where the card's saved secrets live, as Settings → Vault names it.
function machineOf(sessionId: string): string {
  const server = serverOfSession(sessionId);
  return server === LOCAL ? "this machine" : serverName(server);
}

/// What happens to a pasted value, as the server does it: gone after a day
/// unless saved, on the machine Save to Vault names, and a relayed task gets
/// that day-long copy on its own machine where nothing keeps it. "Out of chat
/// and logs" and no more: the agent can read it, so it could still print it.
function lifeLine(keeps: boolean | "some", task: SecretTask | undefined, vault: string): string {
  const out = "Kept out of chat and logs.";
  if (keeps === true) return `${out} Saved on ${vault}.`;
  if (task) return `${out} On ${task.machine} for 24 hours or until it restarts.`;
  if (keeps === "some") return `${out} Unsaved ones go in 24 hours or on a restart.`;
  return `${out} Gone in 24 hours or on a restart.`;
}

/// The card's main answer: the light button with a solid icon. `icon` is
/// there so the demo can put the candidates side by side.
export function ShareButton({
  icon: Icon = ShieldCheckIcon,
  className,
  children = "Share",
  ...props
}: ComponentProps<typeof Button> & { icon?: ComponentType<SVGProps<SVGSVGElement>> }) {
  return (
    // The permission card's Allow once: the app's own button, small.
    <Button size="sm" className={cn("h-8 shrink-0 disabled:opacity-100", className)} {...props}>
      <Icon className="size-4" aria-hidden />
      {children}
    </Button>
  );
}

function hostOf(url: string): string {
  try {
    const u = new URL(url);
    return u.host + (u.pathname === "/" ? "" : u.pathname);
  } catch {
    return url;
  }
}

/// An open secret card, whichever kind: several names asked together draw as
/// one card with a field each, a name asked alone as it always has.
export function SecretCard({
  sessionId,
  asks,
  autoFocus = true,
}: {
  sessionId: string;
  /// The card's asks, from `secretCard`: one, or a group in the order asked.
  asks: SecretRequestedPayload[];
  autoFocus?: boolean;
}) {
  if (asks.length > 1) return <SecretGroupRequest sessionId={sessionId} asks={asks} autoFocus={autoFocus} />;
  const [ask] = asks;
  if (ask.signIn) return <SignInRequest sessionId={sessionId} ask={ask} autoFocus={autoFocus} />;
  return (
    <SecretRequest
      sessionId={sessionId}
      requestId={ask.requestId}
      name={ask.name}
      label={ask.label}
      reason={ask.reason}
      url={ask.url}
      savedNames={ask.savedNames}
      closest={ask.closest}
      task={ask.task}
      autoFocus={autoFocus}
    />
  );
}

type Field = {
  pasting: boolean;
  pick: string;
  filled: boolean;
  keep: boolean;
  auto: boolean;
  declined: boolean;
  /// Paste a new one chosen over Use from another machine.
  chosePaste: boolean;
};

function freshField(ask: SecretRequestedPayload): Field {
  return {
    pasting: !ask.closest,
    pick: ask.closest ?? ask.savedNames?.[0] ?? ask.name,
    filled: false,
    keep: false,
    auto: false,
    declined: false,
    chosePaste: false,
  };
}

/// Several names `dray secret request` asked at once, like an account id
/// beside its key: a field each with its own Save to Vault and Auto, one Share
/// and one Decline for the card. Each field still answers its own ask.
export function SecretGroupRequest({
  sessionId,
  asks,
  autoFocus = true,
}: {
  sessionId: string;
  asks: SecretRequestedPayload[];
  autoFocus?: boolean;
}) {
  const [first] = asks;
  const task = first.task;
  const parties = useSecretParties();
  const asker: Party | null = task ? { id: task.sessionId, title: task.title, machine: task.machine } : null;
  // Keyed by request id: a field answered elsewhere leaves, a late relayed one arrives.
  const [fields, setFields] = useState<Record<string, Field>>({});
  const fieldOf = (ask: SecretRequestedPayload) => fields[ask.requestId] ?? freshField(ask);
  const setField = (ask: SecretRequestedPayload, patch: Partial<Field>) =>
    setFields((prev) => ({ ...prev, [ask.requestId]: { ...(prev[ask.requestId] ?? freshField(ask)), ...patch } }));
  const inputs = useRef(new Map<string, HTMLInputElement>());
  const [picking, setPicking] = useState<SecretRequestedPayload | null>(null);
  const [sending, setSending] = useState<"share" | "decline" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const baseId = useId();
  const inFlight = useRef(false);

  // Once, on arrival: a field the reader is already in keeps the caret.
  const focused = useRef(false);
  useEffect(() => {
    if (!autoFocus || focused.current) return;
    focused.current = true;
    const ask = asks.find((a) => freshField(a).pasting);
    if (ask) inputs.current.get(ask.requestId)?.focus({ preventScroll: true });
  }, [autoFocus, asks]);

  // A row saved nowhere here but on another machine the app reaches offers
  // that one, sealed there to the machine that asked.
  const elsewhereOf = useElsewhere(serverOfSession(sessionId));
  const fromOf = (ask: SecretRequestedPayload): ServerId | null =>
    !ask.closest && !fieldOf(ask).chosePaste ? elsewhereOf(ask.name) : null;
  const pastingOf = (ask: SecretRequestedPayload) => fieldOf(ask).pasting && !fromOf(ask);
  const open = asks.filter((a) => !fieldOf(a).declined);
  const pasted = open.filter(pastingOf);
  // A declined row goes out with Share, so every row declined leaves nothing to share.
  const kept = pasted.filter((a) => fieldOf(a).keep || fieldOf(a).auto).length;
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const vault = useVaultPick(sessionId, task);
  const hereUnset = useVault(serverOfSession(sessionId))?.state === "no_passphrase";
  // A first save on a server vault with no passphrase sets one in the same answer:
  // the picked machine's for a paste, this one's for a saved one read here.
  const needsPassphrase =
    (kept > 0 && vault.noPassphrase) ||
    (hereUnset && !task?.savedThere && open.some((a) => !fieldOf(a).pasting && !fromOf(a)));
  const passReady = !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null;
  const ready = open.length > 0 && pasted.every((a) => fieldOf(a).filled) && passReady;

  const send = async (decline: boolean) => {
    if (inFlight.current || (!decline && !passReady)) return;
    const valueOf = (ask: SecretRequestedPayload) => inputs.current.get(ask.requestId)?.value.trim() ?? "";
    if (!decline) {
      // Enter in a field with another still empty goes on to that one.
      const empty = open.find((a) => pastingOf(a) && !valueOf(a));
      if (empty) {
        inputs.current.get(empty.requestId)?.focus();
        return;
      }
    }
    inFlight.current = true;
    setSending(decline ? "decline" : "share");
    setError(null);
    try {
      const answers = await Promise.all(
        asks.map(async (ask) => {
          const field = fieldOf(ask);
          const from = fromOf(ask);
          if (decline || field.declined) return { requestId: ask.requestId };
          if (from) return sealFrom(sessionId, ask.requestId, ask.name, from);
          if (!field.pasting) return { requestId: ask.requestId, useSaved: true, always: field.auto, from: field.pick };
          const keep = field.keep || field.auto;
          return { requestId: ask.requestId, value: valueOf(ask), keep, always: field.auto, keepOnTask: keep && vault.onTask };
        }),
      );
      const declined = answers.every((a) => Object.keys(a).length === 1);
      const card = { kind: "secret" as const, sessionId, requests: asks.map((a) => ({ requestId: a.requestId, name: a.name })) };
      const passphrase = needsPassphrase && !decline ? newPass.passphrase : null;
      await answerSecretCard("answer_secret_requests", { sessionId, answers, passphrase }, card, declined);
      for (const input of inputs.current.values()) input.value = "";
    } catch (e) {
      setError(String(e));
      setSending(null);
    } finally {
      inFlight.current = false;
    }
  };

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    void send(false);
  };

  const busy = sending !== null;
  const decline = (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon-xs"
          aria-label="Decline"
          className="-my-0.5 shrink-0 rounded-lg text-muted-foreground"
          disabled={busy}
          onClick={() => void send(true)}
        >
          <X className="size-3.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">Decline</TooltipContent>
    </Tooltip>
  );
  const share = (className?: string) => (
    <ShareButton type="submit" className={className} disabled={busy || !ready}>
      {sending === "share" ? "Sharing…" : "Share"}
    </ShareButton>
  );

  /// The field itself: the masked input, or the saved one it would send.
  const control = (ask: SecretRequestedPayload, id: string) => {
    const field = fieldOf(ask);
    const saved = ask.savedNames ?? [];
    const from = fromOf(ask);
    const offered = !ask.closest ? elsewhereOf(ask.name) : null;
    if (from) {
      return (
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {/* Shaped like the field it stands in for, as Use saved is. */}
          <div id={id} className={cn(inputClassName, "flex flex-1 items-center gap-1.5 text-sm")}>
            <KeyIcon className="size-4 shrink-0" aria-hidden />
            <span className="min-w-0 flex-1 truncate">Use from {machineLabel(from)}</span>
          </div>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-8 shrink-0 text-muted-foreground"
            disabled={busy}
            onClick={() => {
              setField(ask, { chosePaste: true });
              requestAnimationFrame(() => inputs.current.get(ask.requestId)?.focus());
            }}
          >
            Paste a new one
          </Button>
        </div>
      );
    }
    if (field.pasting) {
      return (
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {(ask.closest || offered) && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              aria-label={offered ? `Use from ${machineLabel(offered)}` : "Use saved"}
              className="-ml-2 shrink-0 text-muted-foreground"
              disabled={busy}
              onClick={() => setField(ask, offered ? { chosePaste: false } : { pasting: false })}
            >
              <ArrowLeft />
            </Button>
          )}
          <Input
            id={id}
            ref={(el) => {
              if (el) inputs.current.set(ask.requestId, el);
              else inputs.current.delete(ask.requestId);
            }}
            // Masked text rather than a password field, so no password
            // manager offers to save it or fill it in.
            type={MASKED_INPUT_TYPE}
            name={`dray-secret-${ask.requestId}`}
            placeholder="Paste the value"
            className="h-8 rounded-lg px-2.5 font-mono text-sm leading-[18px] [-webkit-text-security:disc] placeholder:font-sans md:text-sm"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            data-1p-ignore
            data-lpignore="true"
            data-bwignore
            data-form-type="other"
            disabled={busy}
            onChange={(e) => {
              const filled = e.currentTarget.value.trim() !== "";
              if (filled !== field.filled) setField(ask, { filled });
            }}
          />
        </div>
      );
    }
    return (
      <div className="flex min-w-0 flex-1 items-center gap-2">
        {/* Shaped like the field it stands in for: what this one sends. */}
        <button
          type="button"
          id={id}
          disabled={busy || saved.length < 2}
          aria-label={saved.length > 1 ? `Use saved ${field.pick}, or pick another` : undefined}
          onClick={() => setPicking(ask)}
          className={cn(
            inputClassName,
            "flex flex-1 items-center gap-1.5 text-left text-sm disabled:pointer-events-auto disabled:cursor-default disabled:bg-transparent disabled:opacity-100 dark:disabled:bg-input/30",
            saved.length > 1 && "cursor-pointer",
          )}
        >
          <KeyIcon className="size-4 shrink-0" aria-hidden />
          <span className="min-w-0 flex-1 truncate">
            Use saved <span className="font-mono">{field.pick}</span>
          </span>
          {saved.length > 1 && <ChevronDown className="size-4 shrink-0 text-muted-foreground" aria-hidden />}
        </button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="h-8 shrink-0 text-muted-foreground"
          disabled={busy}
          onClick={() => {
            setField(ask, { pasting: true });
            requestAnimationFrame(() => inputs.current.get(ask.requestId)?.focus());
          }}
        >
          Paste a new one
        </Button>
      </div>
    );
  };

  const name = (ask: SecretRequestedPayload, id: string, declined: boolean) => (
    <label
      htmlFor={declined ? undefined : id}
      className={cn("min-w-0 flex-1 truncate font-mono text-code font-medium", declined && "text-muted-foreground line-through")}
    >
      {ask.name}
    </label>
  );
  /// Declines one secret, or takes that back. Either way nothing is sent until
  /// Share, so the agent hears about the whole card in one message.
  const rowDecline = (ask: SecretRequestedPayload, declined: boolean) =>
    declined ? (
      <Button
        type="button"
        variant="ghost"
        size="xs"
        className="-my-0.5 shrink-0 text-muted-foreground"
        disabled={busy}
        onClick={() => setField(ask, { declined: false })}
      >
        Undo
      </Button>
    ) : (
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label={`Decline ${ask.name}`}
            className="-my-0.5 shrink-0 rounded-lg text-muted-foreground"
            disabled={busy}
            // Its field unmounts, taking the pasted text with it.
            onClick={() => setField(ask, { declined: true, filled: false })}
          >
            <X className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top">Decline {ask.name}</TooltipContent>
      </Tooltip>
    );
  /// Each secret a row on a tile 4px in from the card's edge, as the issue
  /// card's are, its content still on the card's 16px line: the name and its
  /// own decline, then the field with Save to Vault and Auto as icon toggles
  /// beside it. A declined row folds to its name.
  const body = (
    <div className="flex flex-col gap-3">
      {/* Rows split on the card's own fill, as Settings' rows do on the page's. */}
      <div className="-mx-3 flex flex-col divide-y divide-[var(--permission-card,var(--card))] rounded-[16px] bg-(--veil-raised)">
        {asks.map((ask) => {
          const field = fieldOf(ask);
          const id = `${baseId}-${ask.requestId}`;
          return (
            <div key={ask.requestId} className="flex flex-col gap-2 px-3 py-2">
              <div className="flex min-w-0 items-center gap-2">
                {name(ask, id, field.declined)}
                {asks.length > 1 && rowDecline(ask, field.declined)}
              </div>
              {!field.declined && (
                <div className="flex min-w-0 items-center gap-2 pb-1 text-sm text-foreground">
                  {control(ask, id)}
                  {pastingOf(ask) ? (
                    <IconToggle
                      on={field.keep || field.auto}
                      tip="Save to Vault"
                      icon={<LockClosedIcon />}
                      onPress={() => setField(ask, { keep: !field.keep })}
                      disabled={busy || field.auto}
                    />
                  ) : (
                    // Holds Auto in line with the rows above it.
                    <span className="size-8 shrink-0" />
                  )}
                  {/* Nothing from another machine is kept here, so Auto has nothing to keep. */}
                  {fromOf(ask) ? (
                    <span className="size-8 shrink-0" />
                  ) : (
                    <IconToggle
                      on={field.auto}
                      tip="Let agents use it without asking you"
                      icon={<NewBotIcon />}
                      onPress={() => setField(ask, { auto: !field.auto })}
                      disabled={busy}
                    />
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div className="flex min-w-0 items-center gap-2">
        {share()}
        {kept > 0 && (
          <VaultMachinePicker choices={vault.choices} current={vault.current} onPick={vault.pick} disabled={busy} />
        )}
      </div>
    </div>
  );

  const { label: heading, reason, url } = first;
  return (
    <div className="flex w-full max-w-lg flex-col gap-2 self-start">
      <form
        onSubmit={onSubmit}
        autoComplete="off"
        data-secret-card
        className="flex w-full flex-col gap-3 rounded-[16px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[11px] pb-[15px] shadow-[var(--shadow-raised-card,var(--shadow-card))]"
      >
        <div className="flex flex-col gap-3">
          {asker && (
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={(e) => parties.open(asker, isModClick(e))}
                className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 text-sm leading-5 text-muted-foreground hover:text-foreground"
              >
                <BotAvatar still seed={asker.id} avatar={asker.avatar ?? seededAvatar(asker.id)} className="block size-4 shrink-0" />
                <span className="truncate">{asker.title}</span>
                {asker.machine && <MachineMark machine={asker.machine} />}
              </button>
              {decline}
            </div>
          )}
          <div className="flex min-w-0 flex-col gap-1">
            <div className="flex items-start gap-3">
              <div className="flex min-w-0 flex-1 items-start gap-1.5">
                <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
                <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">{heading ?? `${asks.length} secrets`}</p>
              </div>
              {!asker && decline}
            </div>
            <p className="flex min-w-0 flex-wrap items-center gap-x-1 text-sm leading-5">
              <span className="text-muted-foreground">{reason}</span>
              {url && (
                <button
                  type="button"
                  onClick={() => void openUrl(url).catch(console.error)}
                  className="flex min-w-0 cursor-pointer items-center gap-1 underline-offset-4 hover:underline"
                >
                  <ExternalLink className="size-3 shrink-0" aria-hidden />
                  <span className="truncate">{hostOf(url)}</span>
                </button>
              )}
            </p>
          </div>
        </div>

        <div className="flex flex-col gap-3">
          {body}
          {needsPassphrase && <NewPassphrase value={newPass} onChange={setNewPass} disabled={busy} />}
          {error && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {error}
            </p>
          )}
        </div>
      </form>
      {pasted.length > 0 && (
        <p className="px-[15px] text-ui text-muted-foreground">
          {lifeLine(kept === 0 ? false : kept === pasted.length ? true : "some", task, vault.current.label)}
        </p>
      )}
      {picking && (
        <SecretPicker
          names={picking.savedNames ?? []}
          pick={fieldOf(picking).pick}
          asked={picking.name}
          machine={machineOf(sessionId)}
          onPick={(pick) => setField(picking, { pick })}
          onClose={() => setPicking(null)}
        />
      )}
    </div>
  );
}
