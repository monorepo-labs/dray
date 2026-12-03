import { openUrl } from "@tauri-apps/plugin-opener";
import { KeyIcon, ShieldCheckIcon } from "@heroicons/react/16/solid";
import { ArrowLeft, ChevronDown, ExternalLink, X } from "lucide-react";
import type { ComponentProps, ComponentType, SVGProps } from "react";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import BotAvatar from "@/components/BotAvatar";
import type { Party } from "@/components/chat/PartyChip";
import SecretPicker from "@/components/chat/SecretPicker";
import MachineMark from "@/components/MachineMark";
import { Button } from "@/components/ui/button";
import { Input, inputClassName } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useSecretParties } from "@/hooks/useSecretParties";
import { seededAvatar } from "@/lib/botAvatar";
import { isModClick } from "@/lib/platform";
import { serverName } from "@/lib/servers";
import { invoke, LOCAL, serverOfSession } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { SecretRequestedPayload } from "@/lib/transcript";
import type { SecretTask } from "@/types/events";

type Answer = "paste" | "saved" | "decline";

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

  useEffect(() => {
    if (autoFocus && pasting) inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus, pasting]);

  const send = async (answer: Answer) => {
    const value = answer === "paste" ? inputRef.current?.value.trim() ?? "" : null;
    if (inFlight.current || (answer === "paste" && !value)) return;
    inFlight.current = true;
    setSending(answer);
    setError(null);
    try {
      await invoke("answer_secret_request", {
        sessionId,
        requestId,
        value,
        keep: answer === "paste" && (keep || auto),
        useSaved: answer === "saved",
        always: answer !== "decline" && auto,
        from: answer === "saved" ? pick : null,
      });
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
    void send(pasting ? "paste" : "saved");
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
                <BotAvatar still seed={asker.id} avatar={asker.avatar ?? seededAvatar(asker.id)} className="block size-4 shrink-0 scale-[1.18]" />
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
          {pasting ? (
            <div className="flex min-w-0 items-center gap-2">
              {closest && (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label="Use saved"
                  className="-ml-2 shrink-0 text-muted-foreground"
                  disabled={busy}
                  onClick={() => setPasting(false)}
                >
                  <ArrowLeft />
                </Button>
              )}
              <Input
                ref={inputRef}
                // Masked text rather than a password field, so no password manager
                // offers to save it or fill it in.
                type="text"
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
              <ShareButton type="submit" disabled={busy || !filled}>
                {sending === "paste" ? "Sharing…" : "Share"}
              </ShareButton>
            </div>
          ) : (
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <div className="flex min-w-0 gap-0.5">
                <Button
                  type="submit"
                  autoFocus={autoFocus}
                  disabled={busy}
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

          <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground">
            {pasting && (
              <label htmlFor={keepId} className="flex items-center gap-2">
                <Switch id={keepId} checked={keeps} onCheckedChange={setKeep} disabled={busy || auto} />
                Save to Vault
              </label>
            )}
            <label htmlFor={autoId} className="flex items-center gap-2">
              <Switch id={autoId} checked={auto} onCheckedChange={setAuto} disabled={busy} />
              Let agents use it without asking you
            </label>
          </div>

          {error && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {error}
            </p>
          )}
        </div>
      </form>
      {pasting && <p className="px-[15px] text-ui text-muted-foreground">{lifeLine(keeps, task)}</p>}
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

/// What happens to a pasted value, as the server does it: a file deleted after
/// a day unless saved, and a relayed task always gets that day-long copy on its
/// own machine, whatever this one keeps. "Out of chat and logs" and no more:
/// the agent can read the file, so it could still print it.
function lifeLine(keeps: boolean | "some", task?: SecretTask): string {
  const out = "Kept out of chat and logs.";
  if (task) return `${out} On ${task.machine} for 24 hours.`;
  if (keeps === "some") return `${out} Unsaved ones deleted in 24 hours.`;
  return keeps ? `${out} Saved on this machine.` : `${out} Deleted in 24 hours.`;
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

type Field = { pasting: boolean; pick: string; filled: boolean; keep: boolean; auto: boolean };

function freshField(ask: SecretRequestedPayload): Field {
  return { pasting: !ask.closest, pick: ask.closest ?? ask.savedNames?.[0] ?? ask.name, filled: false, keep: false, auto: false };
}

/// Where a several-name card's per-field switches and Share sit. Takes under
/// review (#1817): picked in a dev build from the row under the card, and
/// gone once one is chosen.
type Take = "A" | "B" | "C" | "D" | "E";
const TAKES: Take[] = ["A", "B", "C", "D", "E"];
const TAKE_KEY = "dray.dev.secretCardTake";
let take: Take = (import.meta.env.DEV && (localStorage.getItem(TAKE_KEY) as Take | null)) || "A";
const takeListeners = new Set<() => void>();

function useTake(): [Take, (next: Take) => void] {
  const [, rerender] = useState(0);
  useEffect(() => {
    const listener = () => rerender((n) => n + 1);
    takeListeners.add(listener);
    return () => void takeListeners.delete(listener);
  }, []);
  const set = (next: Take) => {
    take = next;
    localStorage.setItem(TAKE_KEY, next);
    for (const listener of takeListeners) listener();
  };
  return [take, set];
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
  const [layout, setLayout] = useTake();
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

  const pasted = asks.filter((a) => fieldOf(a).pasting);
  const ready = pasted.every((a) => fieldOf(a).filled);
  const kept = pasted.filter((a) => fieldOf(a).keep || fieldOf(a).auto).length;

  const send = async (decline: boolean) => {
    if (inFlight.current) return;
    const valueOf = (ask: SecretRequestedPayload) => inputs.current.get(ask.requestId)?.value.trim() ?? "";
    if (!decline) {
      // Enter in a field with another still empty goes on to that one.
      const empty = asks.find((a) => fieldOf(a).pasting && !valueOf(a));
      if (empty) {
        inputs.current.get(empty.requestId)?.focus();
        return;
      }
    }
    inFlight.current = true;
    setSending(decline ? "decline" : "share");
    setError(null);
    const answers = asks.map((ask) => {
      const field = fieldOf(ask);
      if (decline) return { requestId: ask.requestId };
      if (!field.pasting) return { requestId: ask.requestId, useSaved: true, always: field.auto, from: field.pick };
      return { requestId: ask.requestId, value: valueOf(ask), keep: field.keep || field.auto, always: field.auto };
    });
    try {
      await invoke("answer_secret_requests", { sessionId, answers });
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
    if (field.pasting) {
      return (
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {ask.closest && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              aria-label="Use saved"
              className="-ml-2 shrink-0 text-muted-foreground"
              disabled={busy}
              onClick={() => setField(ask, { pasting: false })}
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
            type="text"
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

  /// One field's two switches. `short` labels them Vault and Auto, as
  /// Settings → Vault does; Save to Vault shows only while pasting, as on
  /// the single card.
  const switches = (ask: SecretRequestedPayload, id: string, short: boolean) => {
    const field = fieldOf(ask);
    return (
      <>
        {field.pasting && (
          <label htmlFor={`${id}-keep`} className="flex shrink-0 items-center gap-2">
            <Switch
              id={`${id}-keep`}
              checked={field.keep || field.auto}
              onCheckedChange={(keep) => setField(ask, { keep })}
              disabled={busy || field.auto}
            />
            {short ? "Vault" : "Save to Vault"}
          </label>
        )}
        <label htmlFor={`${id}-auto`} className="flex shrink-0 items-center gap-2">
          <Switch id={`${id}-auto`} checked={field.auto} onCheckedChange={(auto) => setField(ask, { auto })} disabled={busy} />
          {short ? "Auto" : "Let agents use it without asking you"}
        </label>
      </>
    );
  };

  const label = (ask: SecretRequestedPayload, id: string) => (
    <label htmlFor={id} className="truncate font-mono text-sm leading-5 text-muted-foreground">
      {ask.name}
    </label>
  );
  const switchRow = "flex flex-wrap items-center gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground";

  const body = (() => {
    switch (layout) {
      // Each field is the single card's body again: field, then its switches.
      case "A":
      case "D":
        return (
          <div className="flex flex-col gap-5">
            {asks.map((ask, i) => {
              const id = `${baseId}-${ask.requestId}`;
              const last = i === asks.length - 1;
              return (
                <div key={ask.requestId} className="flex min-w-0 flex-col gap-1.5">
                  {label(ask, id)}
                  <div className="flex flex-col gap-3">
                    <div className="flex min-w-0 items-center gap-2">
                      {control(ask, id)}
                      {layout === "D" && last && share()}
                    </div>
                    <div className={switchRow}>{switches(ask, id, false)}</div>
                  </div>
                </div>
              );
            })}
            {layout === "A" && <div className="flex">{share()}</div>}
          </div>
        );
      // Each field's switches on its own line, labelled short.
      case "B":
        return (
          <div className="flex flex-col gap-3">
            {asks.map((ask) => {
              const id = `${baseId}-${ask.requestId}`;
              return (
                <div key={ask.requestId} className="flex min-w-0 flex-col gap-1.5">
                  {label(ask, id)}
                  <div className="flex min-w-0 items-center gap-4">
                    {control(ask, id)}
                    <div className="flex w-[148px] shrink-0 items-center justify-end gap-4 text-sm leading-5 text-muted-foreground">
                      {switches(ask, id, true)}
                    </div>
                  </div>
                </div>
              );
            })}
            <div className="flex pt-1">{share()}</div>
          </div>
        );
      // C as a table: a header row, and every row and column ruled.
      case "E":
        return (
          <div className="flex flex-col gap-3">
            <div className="divide-y divide-border overflow-hidden rounded-lg border border-border">
              <div className="flex divide-x divide-border bg-muted/50 text-sm leading-5 text-muted-foreground">
                <span className="min-w-0 flex-1 px-3 py-1.5">Secret</span>
                <span className="w-16 shrink-0 py-1.5 text-center">Vault</span>
                <span className="w-16 shrink-0 py-1.5 text-center">Auto</span>
              </div>
              {asks.map((ask) => {
                const field = fieldOf(ask);
                const id = `${baseId}-${ask.requestId}`;
                return (
                  <div key={ask.requestId} className="flex divide-x divide-border">
                    <div className="flex min-w-0 flex-1 flex-col gap-1.5 px-3 py-2.5">
                      {label(ask, id)}
                      {control(ask, id)}
                    </div>
                    <div className="flex w-16 shrink-0 items-center justify-center">
                      {field.pasting && (
                        <Switch
                          aria-label={`Save ${ask.name} to Vault`}
                          checked={field.keep || field.auto}
                          onCheckedChange={(keep) => setField(ask, { keep })}
                          disabled={busy || field.auto}
                        />
                      )}
                    </div>
                    <div className="flex w-16 shrink-0 items-center justify-center">
                      <Switch
                        aria-label={`Let agents use ${ask.name} without asking you`}
                        checked={field.auto}
                        onCheckedChange={(auto) => setField(ask, { auto })}
                        disabled={busy}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
            <div className="flex">{share()}</div>
          </div>
        );
      // A grid: the switches in columns, named once above them.
      case "C":
        return (
          <div className="flex flex-col gap-3">
            <div className="grid grid-cols-[minmax(0,1fr)_44px_44px] items-center gap-x-4 gap-y-1.5 text-sm leading-5">
              <span />
              <span className="text-center text-muted-foreground">Vault</span>
              <span className="text-center text-muted-foreground">Auto</span>
              {asks.map((ask) => {
                const field = fieldOf(ask);
                const id = `${baseId}-${ask.requestId}`;
                return (
                  <div key={ask.requestId} className="contents">
                    <div className="col-span-3 pt-1.5">{label(ask, id)}</div>
                    {control(ask, id)}
                    <div className="flex justify-center">
                      {field.pasting && (
                        <Switch
                          aria-label={`Save ${ask.name} to Vault`}
                          checked={field.keep || field.auto}
                          onCheckedChange={(keep) => setField(ask, { keep })}
                          disabled={busy || field.auto}
                        />
                      )}
                    </div>
                    <div className="flex justify-center">
                      <Switch
                        aria-label={`Let agents use ${ask.name} without asking you`}
                        checked={field.auto}
                        onCheckedChange={(auto) => setField(ask, { auto })}
                        disabled={busy}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
            <div className="flex pt-1">{share()}</div>
          </div>
        );
    }
  })();

  const { label: heading, reason, url } = first;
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
                <BotAvatar still seed={asker.id} avatar={asker.avatar ?? seededAvatar(asker.id)} className="block size-4 shrink-0 scale-[1.18]" />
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
          {error && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {error}
            </p>
          )}
        </div>
      </form>
      {pasted.length > 0 && (
        <p className="px-[15px] text-ui text-muted-foreground">
          {lifeLine(kept === 0 ? false : kept === pasted.length ? true : "some", task)}
        </p>
      )}
      {import.meta.env.DEV && (
        <div className="flex items-center gap-1 px-[15px] text-ui text-muted-foreground">
          Take
          {TAKES.map((t) => (
            <Button key={t} type="button" size="xs" variant={t === layout ? "secondary" : "ghost"} onClick={() => setLayout(t)}>
              {t}
            </Button>
          ))}
        </div>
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
