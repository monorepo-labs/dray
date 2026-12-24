import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ArrowRightEndOnRectangleIcon,
  ArrowTopRightOnSquareIcon,
  CheckIcon,
  DocumentDuplicateIcon,
} from "@heroicons/react/16/solid";
import { X } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";

import BotAvatar from "@/components/BotAvatar";
import type { Party } from "@/components/chat/PartyChip";
import { ShareButton } from "@/components/chat/SecretRequest";
import MachineMark from "@/components/MachineMark";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useCopied } from "@/hooks/useCopied";
import { useSecretParties } from "@/hooks/useSecretParties";
import { seededAvatar } from "@/lib/botAvatar";
import { isModClick } from "@/lib/platform";
import { keepCaret } from "@/lib/secretKeys";
import { invoke } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { SecretRequestedPayload } from "@/lib/transcript";

type Answer = "done" | "send" | "decline";

/// An agent asking the reader to sign in somewhere with `dray secret signin`:
/// the secret card's shell, with Open and Done in place of a field. A device
/// code shows big in a tile, copied by a click on it or Copy; a page that
/// shows a code to paste back gets two steps instead, Open then paste and
/// Send. Yogesh's design, in Paper's Sign-in card page.
export default function SignInRequest({
  sessionId,
  ask,
  autoFocus = true,
}: {
  sessionId: string;
  ask: SecretRequestedPayload;
  /// False in the crew column, where the caret belongs to another session.
  autoFocus?: boolean;
}) {
  const signIn = ask.signIn!;
  const url = ask.url ?? "";
  const parties = useSecretParties();
  const asker: Party | null = ask.task ? { id: ask.task.sessionId, title: ask.task.title, machine: ask.task.machine } : null;
  const [sending, setSending] = useState<Answer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filled, setFilled] = useState(false);
  const [copied, copy] = useCopied();
  const inputRef = useRef<HTMLInputElement>(null);
  // Enter and a click can both submit before a render.
  const inFlight = useRef(false);

  useEffect(() => {
    if (autoFocus && signIn.paste) inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus, signIn.paste]);

  const send = async (answer: Answer) => {
    const value = answer === "send" ? (inputRef.current?.value.trim() ?? "") : null;
    if (inFlight.current || (answer === "send" && !value)) return;
    inFlight.current = true;
    setSending(answer);
    setError(null);
    const reply = answer === "done" ? { done: true } : answer === "send" ? { value } : {};
    try {
      await invoke("answer_secret_requests", { sessionId, answers: [{ requestId: ask.requestId, ...reply }] });
      if (inputRef.current) inputRef.current.value = "";
    } catch (e) {
      setError(String(e));
      setSending(null);
    } finally {
      inFlight.current = false;
    }
  };

  const onSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    keepCaret(e.currentTarget);
    void send(signIn.paste ? "send" : "done");
  };

  // The system browser, never the session's: the agent can drive that one.
  // A client served to a plain browser has no opener plugin, so a new tab.
  const open = () =>
    void openUrl(url).catch(() => {
      const tab = window.open(url, "_blank");
      if (tab) tab.opener = null;
      else setError(`Couldn't open ${host}`);
    });
  const busy = sending !== null;
  const host = hostOf(url);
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
  // Open and Done share the row, each half a target big enough to hit, at
  // the secret card's own control size: the Paper finals drew them a size up.
  const actions = (
    <div className="flex gap-2">
      <Button type="button" variant="secondary" size="sm" className="h-8 min-w-0 flex-1" disabled={busy} onClick={open}>
        <ArrowTopRightOnSquareIcon className="size-4" aria-hidden />
        <span className="truncate">Open {host}</span>
      </Button>
      {/* The secret card's own Share, so the two answers read as one button. */}
      <ShareButton type="submit" icon={CheckIcon} className="min-w-0 flex-1" disabled={busy}>
        {sending === "done" ? "Done…" : "Done"}
      </ShareButton>
    </div>
  );

  let body: ReactNode;
  if (signIn.paste) {
    body = (
      // Runs nearly the card's width, 4px in, as the grouped secret card's
      // tile does, its content still on the card's text line.
      <div className="-mx-3 flex flex-col divide-y divide-[var(--permission-card,var(--card))] rounded-[16px] bg-(--veil-raised)">
        <div className="flex min-w-0 items-center gap-2 px-3 py-2">
          <Step n={1} />
          <span className="min-w-0 flex-1 truncate text-sm leading-5">{host}</span>
          <Button type="button" variant="secondary" size="sm" className="h-8 shrink-0" disabled={busy} onClick={open}>
            <ArrowTopRightOnSquareIcon className="size-4" aria-hidden />
            Open
          </Button>
        </div>
        <div className="flex min-w-0 items-center gap-2 px-3 py-2">
          <Step n={2} />
          <Input
            ref={inputRef}
            type="text"
            data-secret-field
            name={`dray-signin-${ask.requestId}`}
            aria-label={`Code from ${signIn.service}`}
            placeholder="Paste the code"
            className="h-8 rounded-lg bg-(--permission-card,var(--card)) px-2.5 text-sm md:text-sm"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            data-1p-ignore
            data-lpignore="true"
            data-bwignore
            data-form-type="other"
            busy={busy}
            aria-invalid={error !== null || undefined}
            onChange={(e) => setFilled(e.currentTarget.value.trim() !== "")}
          />
          <ShareButton type="submit" icon={CheckIcon} disabled={busy || !filled}>
            {sending === "send" ? "Sending…" : "Send"}
          </ShareButton>
        </div>
      </div>
    );
  } else if (signIn.code) {
    const code = signIn.code;
    body = (
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-2 rounded-[16px] bg-(--veil-raised) px-3 py-2">
          {/* Holds the code centred against Copy on the other side. */}
          <span className="size-8 shrink-0" aria-hidden />
          <button
            type="button"
            aria-label={`Copy ${code}`}
            onClick={() => void copy(code)}
            className="min-w-0 flex-1 cursor-pointer text-center text-xl leading-8 font-medium tracking-[0.06em] tabular-nums wrap-anywhere"
          >
            {code}
          </button>
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                type="button"
                variant="secondary"
                size="icon"
                aria-label="Copy"
                className="shrink-0"
                onClick={() => void copy(code)}
              >
                {copied === code ? <CheckIcon aria-hidden /> : <DocumentDuplicateIcon aria-hidden />}
              </Button>
            </TooltipTrigger>
            <TooltipContent side="top">{copied === code ? "Copied" : "Copy"}</TooltipContent>
          </Tooltip>
        </div>
        {actions}
      </div>
    );
  } else {
    body = actions;
  }

  return (
    <div className="flex w-full max-w-lg flex-col gap-2 self-start">
      <form
        onSubmit={onSubmit}
        autoComplete="off"
        data-secret-card
        className={cn(
          "flex w-full flex-col gap-[18px] rounded-[18px] border border-[var(--card-edge,var(--border))] bg-[var(--permission-card,var(--card))] px-[15px] pt-[13px] shadow-[var(--shadow-raised-card,var(--shadow-card))]",
          // The steps tile sits 4px off the card's foot as off its sides.
          signIn.paste ? "pb-[3px]" : "pb-[15px]",
        )}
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
                <ArrowRightEndOnRectangleIcon className="my-0.5 size-4 shrink-0" aria-hidden />
                <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">Sign in to {signIn.service}</p>
              </div>
              {!asker && decline}
            </div>
            <p className="min-w-0 text-sm leading-5 text-muted-foreground">{ask.reason}</p>
          </div>
        </div>
        {body}
        {error && (
          <p role="alert" className={cn("text-ui text-destructive wrap-anywhere", signIn.paste && "-mt-3 pb-3")}>
            {error}
          </p>
        )}
      </form>
    </div>
  );
}

/// A step's number on the paste card: greys, no white and no shadow.
function Step({ n }: { n: number }) {
  return (
    <span
      aria-hidden
      className="flex size-5 shrink-0 items-center justify-center rounded-full bg-[color-mix(in_oklab,var(--foreground)_8%,transparent)] text-xs leading-4 font-medium text-muted-foreground"
    >
      {n}
    </span>
  );
}

/// The link's host for a button's label: github.com for github.com/login/device.
export function hostOf(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./, "");
  } catch {
    return url;
  }
}
