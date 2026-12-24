import { openUrl } from "@tauri-apps/plugin-opener";
import { ExclamationCircleIcon, KeyIcon, LockClosedIcon, LockOpenIcon, ShieldCheckIcon, TrashIcon } from "@heroicons/react/16/solid";
import { ArrowLeft, ChevronDown, ExternalLink, X } from "lucide-react";
import type { ComponentProps, ComponentType, ReactNode, SVGProps } from "react";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import BotAvatar from "@/components/BotAvatar";
import type { Party } from "@/components/chat/PartyChip";
import SecretPicker from "@/components/chat/SecretPicker";
import SignInRequest from "@/components/chat/SignInRequest";
import VaultMenu, { type VaultRow } from "@/components/chat/VaultMenu";
import { useVaultPick, VaultMachinePicker } from "@/components/chat/VaultMachinePicker";
import { PassphraseInput } from "@/components/chat/VaultUnlock";
import { NewBotIcon } from "@/components/icons/SidebarIcons";
import MachineIcon from "@/components/MachineIcon";
import MachineMark from "@/components/MachineMark";
import { IconToggle } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input, inputClassName } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useSecretParties } from "@/hooks/useSecretParties";
import { seededAvatar } from "@/lib/botAvatar";
import { isModClick } from "@/lib/platform";
import { serverName } from "@/lib/servers";
import { noteWait, passphraseProblem, resetVault, taskVault, useLockedVaults, useVault, useVaultWait } from "@/lib/serverVault";
import { keepCaret } from "@/lib/secretKeys";
import { machineLabel, sealFrom, useHolders, useSavedElsewhere } from "@/lib/serverSecrets";
import { LOCAL, serverOfSession, type ServerId } from "@/lib/transport";
import { answerSecretCard } from "@/lib/heldAnswers";
import { cn, MASKED_INPUT_TYPE } from "@/lib/utils";
import { tooManyTries } from "@/lib/vaultWait";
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
  const server = serverOfSession(sessionId);
  const inputRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLButtonElement>(null);
  const passRef = useRef<HTMLInputElement>(null);
  const [filled, setFilled] = useState(false);
  const [keep, setKeep] = useState(true);
  const [auto, setAuto] = useState(false);
  const [sending, setSending] = useState<Answer | "reset" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const keepId = useId();
  const autoId = useId();
  // Enter and a click can both submit before a render.
  const inFlight = useRef(false);
  // Saved on other machines the app reaches, sealed there to the machine
  // that asked — a relayed task's own machine. The asked name saved nowhere
  // here but on one of them is offered first; only an open vault can seal.
  // A card offering the task machine's own copy lists that machine as its
  // own, so the bot's machine is one more to seal from.
  const others = useSavedElsewhere(server, !!task?.savedThere);
  const offered = closest ? null : (others.find((o) => o.name === name && !o.locked) ?? null);
  // A vault reset here leaves nothing of this machine's to pick.
  const [wasReset, setWasReset] = useState(false);
  const rows: VaultRow[] = [...(wasReset ? [] : savedNames.map((n) => ({ name: n, server: null }))), ...others];
  const [chosen, setChosen] = useState<VaultRow | "paste" | null>(null);
  // Where Paste a new one's back arrow returns to.
  const [back, setBack] = useState<VaultRow | null>(null);
  const choice: VaultRow | "paste" =
    chosen ?? (closest ? { name: closest, server: null } : offered ? { name, server: offered.server } : "paste");
  const pasting = choice === "paste";
  const elsewhere = choice !== "paste" && choice.server !== null ? { name: choice.name, server: choice.server } : null;
  const fromElsewhere = elsewhere !== null;
  const pick = choice !== "paste" && choice.server === null ? choice.name : (closest ?? name);
  const toPaste = () => {
    if (choice !== "paste") setBack(choice);
    setChosen("paste");
    requestAnimationFrame(() => inputRef.current?.focus({ preventScroll: true }));
  };
  const choose = (row: VaultRow) => {
    setChosen(row);
    setBack(null);
    setWrong(false);
    setError(null);
    requestAnimationFrame(() => (mainRef.current ?? passRef.current)?.focus());
  };
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const [unlockPass, setUnlockPass] = useState("");
  const [wrong, setWrong] = useState(false);
  const [resetting, setResetting] = useState(false);
  const vault = useVaultPick(sessionId, task);
  const here = useVault(server);
  const hereUnset = here?.state === "no_passphrase";
  // The saved one sits behind a locked passphrase vault: the task's, or this machine's.
  const lockedThere = task?.savedThere ? !!task.locked : here?.state === "locked" && here.keeper === "passphrase";
  const locked = !pasting && !fromElsewhere && lockedThere;
  // The title names what was asked for, so another name is said before it is shared.
  const saysPick = locked && (pick !== name || closest !== name);
  // Forgot passphrase resets the vault the card can reach: this machine's.
  const resettable = !task?.savedThere;
  // A copy from another machine is kept only where Auto asks for it, and a
  // relayed one only on a task machine that keeps what it is sent.
  const keepsFromElsewhere = !task || !!task.keeps;
  const keeps = keep || auto;
  const hereLocked = here?.state === "locked" && here.keeper === "passphrase";
  // A save into a locked vault: a paste kept on the picked machine, or a copy
  // Auto keeps where the card's answer lands.
  const saveLocked = locked
    ? false
    : fromElsewhere
      ? auto && keepsFromElsewhere && (task ? !!task.locked : hereLocked)
      : pasting && keeps && vault.locked;
  const needsPassphrase = locked || saveLocked
    ? false
    : fromElsewhere
      ? auto && keepsFromElsewhere && (task ? !!task.noPassphrase : hereUnset)
      : pasting
        ? keeps && vault.noPassphrase
        : !task?.savedThere && hereUnset;
  const opens = locked || saveLocked;
  // The vault that passphrase is for: the task's machine's, or this one's.
  const opensThere = locked ? !!task?.savedThere : fromElsewhere ? !!task : vault.onTask;
  const opening = opensThere && task ? taskVault(server, task.machineId) : server;
  const left = useVaultWait(opening);
  const wait = opens ? left : 0;
  const passReady =
    wait === 0 &&
    (saveLocked ? unlockPass !== "" : !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null);

  useEffect(() => {
    if (autoFocus && pasting && !fromElsewhere) inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus, pasting, fromElsewhere]);
  // Leaving the paste unmounts the field and its text: Share mustn't read it as filled.
  useEffect(() => {
    if (!pasting) setFilled(false);
  }, [pasting]);

  const send = async (answer: Answer) => {
    const value = answer === "paste" ? inputRef.current?.value.trim() ?? "" : null;
    if (inFlight.current || (answer === "paste" && !value)) return;
    if (answer === "saved" && locked && !unlockPass) return;
    if (answer !== "decline" && !passReady) return;
    inFlight.current = true;
    setSending(answer);
    setError(null);
    try {
      const card = { kind: "secret" as const, sessionId, requests: [{ requestId, name }] };
      const passphrase =
        answer === "decline" ? null : opens ? unlockPass : needsPassphrase ? newPass.passphrase : null;
      if (answer === "elsewhere" && elsewhere) {
        const sealed = await sealFrom(sessionId, requestId, name, elsewhere.server, elsewhere.name);
        const kept = auto && keepsFromElsewhere;
        const answers = [{ ...sealed, keep: kept, always: kept }];
        await answerSecretCard("answer_secret_requests", { sessionId, answers, passphrase }, card, false);
        return;
      }
      const reply = {
        requestId,
        value,
        keep: answer === "paste" && keeps,
        keepOnTask: answer === "paste" && keeps && vault.onTask,
        useSaved: answer === "saved",
        always: answer !== "decline" && auto,
        from: answer === "saved" ? pick : null,
      };
      // The several-name command with one field: the one-name command's
      // arguments are fixed for phones that send them, and carry no machine pick.
      await answerSecretCard("answer_secret_requests", { sessionId, answers: [reply], passphrase }, card, answer === "decline");
      if (inputRef.current) inputRef.current.value = "";
    } catch (e) {
      // A wrong passphrase reddens its field; the words would only repeat it.
      if (answer !== "decline" && opens && String(e).includes("wrong passphrase")) setWrong(true);
      else if (answer !== "decline" && opens && noteWait(opening, e)) setWrong(false);
      // A keeping machine from before sealed under its own name, which the
      // asking one can't open as the asked name.
      else if (answer === "elsewhere" && elsewhere && elsewhere.name !== name && String(e).includes("did not open"))
        setError(`${machineLabel(elsewhere.server)} needs updating to send a secret under another name`);
      else setError(String(e));
      setSending(null);
    } finally {
      inFlight.current = false;
    }
  };

  const reset = async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    setSending("reset");
    setError(null);
    try {
      await resetVault(server);
      // Nothing saved is left, so the card asks for a paste and a new passphrase.
      setResetting(false);
      setWrong(false);
      setUnlockPass("");
      setWasReset(true);
      setBack(null);
      setChosen("paste");
    } catch (e) {
      setError(String(e));
    } finally {
      setSending(null);
      inFlight.current = false;
    }
  };

  const onSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (resetting) return;
    keepCaret(e.currentTarget);
    void send(locked ? "saved" : fromElsewhere ? "elsewhere" : pasting ? "paste" : "saved");
  };

  const busy = sending !== null;
  const menu = { asked: name, rows, current: choice === "paste" ? null : choice, onPick: choose, disabled: busy };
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
  const share = (
    <ShareButton type="submit" className={cn(wait > 0 && WAITING)} disabled={busy || !filled || !passReady}>
      {sending === "paste" ? "Sharing…" : "Share"}
    </ShareButton>
  );
  const autoSwitch = (
    <label htmlFor={autoId} className="flex max-w-full min-w-0 items-center gap-2">
      <Switch id={autoId} checked={auto} onCheckedChange={setAuto} disabled={busy} />
      <span className="truncate">Let agents use it without asking you</span>
    </label>
  );
  const textButton = (text: string, onClick: () => void) => (
    <Button type="button" variant="ghost" size="sm" className="-mr-2.5 h-8 shrink-0 text-sm" disabled={busy} onClick={onClick}>
      {text}
    </Button>
  );
  const savedOn = task?.savedThere ? task.machine : machineLabel(server);
  const life = resetting
    ? lifeLine(null)
    : locked || (!pasting && !fromElsewhere)
      ? lifeLine(savedOn)
      : fromElsewhere
        ? lifeLine(auto && keepsFromElsewhere ? (task?.machine ?? machineLabel(server)) : false)
        : lifeLine(keeps ? vault.current.label : false);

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
        <div className="flex flex-col gap-2">
          {asker && <AskerRow asker={asker} onOpen={parties.open} />}
          <div className="flex min-w-0 flex-col gap-1.5">
            <div className="flex items-start gap-3">
              <div className="flex min-w-0 flex-1 items-start gap-1.5">
                <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
                <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">{label ?? name}</p>
                {(locked || resetting) && (
                  <LockClosedIcon className="my-0.5 size-4 shrink-0 text-muted-foreground" aria-label="Vault locked" />
                )}
              </div>
              {decline}
            </div>
            <Reason reason={reason} url={url} />
          </div>
        </div>

        <div className="flex flex-col gap-3">
          {resetting ? (
            <div className="flex min-w-0 items-center gap-2">
              <div className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-lg bg-muted px-2.5 text-sm">
                <MachineIcon server={server} className="size-4 shrink-0" />
                <span className="min-w-0 flex-1 truncate">{machineLabel(server)}</span>
                <KeyIcon className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
                <span className="shrink-0 text-muted-foreground">{secretsCount(savedNames.length)}</span>
              </div>
              <Button type="button" variant="destructive" size="sm" className={SOLID_DESTRUCTIVE} disabled={busy} onClick={() => void reset()}>
                <TrashIcon className="size-4" aria-hidden />
                {sending === "reset" ? "Resetting…" : "Reset vault"}
              </Button>
            </div>
          ) : saysPick ? (
            rows.length > 1 ? (
              <VaultMenu {...menu}>
                <SavedPick pick={pick} many disabled={busy} />
              </VaultMenu>
            ) : (
              <SavedPick pick={pick} />
            )
          ) : null}
          {locked && !resetting ? (
            <div className="flex min-w-0 items-center gap-2">
              <IconField
                ref={passRef}
                icon={<LockClosedIcon />}
                invalid={wrong || wait > 0}
                aria-label="Vault passphrase"
                placeholder="Passphrase"
                autoFocus={autoFocus}
                value={unlockPass}
                busy={busy}
                onChange={(e) => {
                  setUnlockPass(e.currentTarget.value);
                  setWrong(false);
                }}
              />
              <Button type="submit" size="sm" className={cn("h-8 shrink-0", wait === 0 && "disabled:opacity-100")} disabled={busy || !unlockPass || !passReady}>
                <LockOpenIcon className="size-4" aria-hidden />
                {sending === "saved" ? "Unlocking…" : "Unlock and share"}
              </Button>
            </div>
          ) : null}
          {resetting || locked ? null : fromElsewhere && elsewhere ? (
            <div className="flex min-w-0 items-center gap-2">
              <div className="flex min-w-0 gap-0.5">
                <Button
                  ref={mainRef}
                  type="submit"
                  autoFocus={autoFocus}
                  disabled={busy || !passReady}
                  size="sm"
                  className={cn("h-8 min-w-0 shrink", rows.length > 1 && "rounded-r-none")}
                >
                  <MachineIcon server={elsewhere.server} className="size-4" />
                  <span className="truncate">
                    {sending === "elsewhere"
                      ? "Sending…"
                      : elsewhere.name === name
                        ? `Use from ${machineLabel(elsewhere.server)}`
                        : `Use ${elsewhere.name} from ${machineLabel(elsewhere.server)}`}
                  </span>
                </Button>
                {rows.length > 1 && <PickAnother {...menu} />}
              </div>
              <Button type="button" variant="ghost" size="sm" className="h-8 shrink-0 text-sm" disabled={busy} onClick={toPaste}>
                Paste a new one
              </Button>
            </div>
          ) : pasting ? (
            <div className="flex min-w-0 items-center gap-2">
              {back && (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={back.server !== null ? `Use from ${machineLabel(back.server)}` : "Use saved"}
                  className="-ml-2 shrink-0 text-muted-foreground"
                  disabled={busy}
                  onClick={() => {
                    setChosen(back);
                    setBack(null);
                  }}
                >
                  <ArrowLeft />
                </Button>
              )}
              <div className="relative min-w-0 flex-1">
              <Input
                ref={inputRef}
                // Masked text rather than a password field, so no password manager
                // offers to save it or fill it in.
                type={MASKED_INPUT_TYPE}
                data-secret-field
                name={`dray-secret-${requestId}`}
                aria-label={label ?? name}
                placeholder={rows.length > 0 ? "Paste the value, or pick a saved one" : "Paste the value"}
                className={cn(
                  "h-8 rounded-lg px-2.5 text-sm leading-[18px] [-webkit-text-security:disc] md:text-sm",
                  rows.length > 0 && "pr-9",
                )}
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
              {rows.length > 0 && (
                <span className="absolute top-1/2 right-1 flex -translate-y-1/2">
                  {/* Dropped from the field: its right edge, just under it. */}
                  <VaultMenu {...menu} align="end" alignOffset={-4} sideOffset={9}>
                    <Button
                      type="button"
                      variant="ghost"
                      size="xs"
                      aria-label="Use a saved secret"
                      disabled={busy}
                      className="h-6 gap-1 rounded-md px-1.5 text-muted-foreground data-[state=open]:bg-accent data-[state=open]:text-accent-foreground"
                    >
                      <KeyIcon className="size-3.5" aria-hidden />
                      <ChevronDown className="size-3" aria-hidden />
                    </Button>
                  </VaultMenu>
                </span>
              )}
              </div>
              {!needsPassphrase && !saveLocked && share}
            </div>
          ) : (
            <div className="flex min-w-0 items-center gap-2">
              <div className="flex min-w-0 gap-0.5">
                <Button
                  ref={mainRef}
                  type="submit"
                  autoFocus={autoFocus}
                  disabled={busy || !passReady}
                  size="sm"
                  className={cn("h-8 min-w-0 shrink", rows.length > 1 && "rounded-r-none")}
                >
                  <KeyIcon className="size-4" />
                  <span className="truncate">Use saved {pick}</span>
                </Button>
                {rows.length > 1 && <PickAnother {...menu} />}
              </div>
              <Button type="button" variant="ghost" size="sm" className="h-8 shrink-0 text-sm" disabled={busy} onClick={toPaste}>
                Paste a new one
              </Button>
            </div>
          )}

          {resetting ? (
            <div className="flex justify-end">{textButton("Back", () => setResetting(false))}</div>
          ) : locked ? (
            <div className="flex items-center justify-between gap-x-5 gap-y-2 text-sm leading-5 text-muted-foreground">
              {autoSwitch}
              {/* An empty field keeps Paste in reach, the one way on during a wait. */}
              {(wrong || (wait > 0 && unlockPass !== "")) && resettable
                ? textButton("Forgot passphrase", () => setResetting(true))
                : textButton("Paste a new one", toPaste)}
            </div>
          ) : (
            // A row each: side by side leaves no room for the machine's name.
            <div className="flex min-w-0 flex-col items-start gap-2 text-sm leading-5 text-muted-foreground">
              {pasting && !fromElsewhere && (
                <div className="flex h-7 max-w-full min-w-0 items-center gap-2">
                  <label htmlFor={keepId} className="flex shrink-0 items-center gap-2 whitespace-nowrap">
                    <Switch id={keepId} checked={keeps} onCheckedChange={setKeep} disabled={busy || auto} />
                    Save to Vault
                  </label>
                  {keeps && (
                    <VaultMachinePicker
                      sessionId={sessionId}
                      task={task}
                      choices={vault.choices}
                      current={vault.current}
                      onPick={vault.pick}
                      disabled={busy}
                    />
                  )}
                </div>
              )}
              {(!fromElsewhere || keepsFromElsewhere) && autoSwitch}
            </div>
          )}

          {needsPassphrase && (
            <NewPassphraseRow value={newPass} onChange={setNewPass} busy={busy}>
              {fromElsewhere ? null : pasting ? share : null}
            </NewPassphraseRow>
          )}

          {saveLocked && (
            <UnlockRow
              value={unlockPass}
              wrong={wrong || wait > 0}
              busy={busy}
              onChange={(next) => {
                setUnlockPass(next);
                setWrong(false);
              }}
            >
              {fromElsewhere ? null : share}
            </UnlockRow>
          )}

          {(error || (wait > 0 && !resetting)) && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {wait > 0 && !resetting ? tooManyTries(wait) : error}
            </p>
          )}
        </div>
      </form>
      <p className="px-[15px] text-ui text-muted-foreground">{life}</p>
    </div>
  );
}

/// The split button's ⌄: the vault menu, from under it and over the card.
function PickAnother(props: Omit<ComponentProps<typeof VaultMenu>, "children">) {
  return (
    <VaultMenu {...props} align="end">
      <Button type="button" aria-label="Pick another saved secret" disabled={props.disabled} size="icon-sm" className="size-8 rounded-l-none">
        <ChevronDown />
      </Button>
    </VaultMenu>
  );
}

/// Shaped like the field it stands in for: the saved one a card sends, with a ⌄
/// where there is another to pick. A long name wraps: cut short, it could hide
/// the `_PROD` that tells it from another.
function SavedPick({ pick, many = false, disabled, className, ...props }: ComponentProps<"button"> & { pick: string; many?: boolean }) {
  return (
    <button
      type="button"
      aria-label={many ? `Use saved ${pick}, or pick another` : undefined}
      {...props}
      disabled={disabled || !many}
      className={cn(
        inputClassName,
        "flex h-auto min-h-8 items-center gap-1.5 text-left text-sm disabled:pointer-events-auto disabled:cursor-default disabled:bg-transparent disabled:opacity-100 dark:disabled:bg-input/30",
        many && "cursor-pointer",
        className,
      )}
    >
      <KeyIcon className="size-4 shrink-0" aria-hidden />
      <span className="min-w-0 flex-1 wrap-anywhere">Use saved {pick}</span>
      {many && <ChevronDown className="size-4 shrink-0 text-muted-foreground" aria-hidden />}
    </button>
  );
}

/// The task that asked, on a bot's card: its face, title and machine.
function AskerRow({ asker, onOpen }: { asker: Party; onOpen: (party: Party, alone: boolean) => void }) {
  return (
    <button
      type="button"
      onClick={(e) => onOpen(asker, isModClick(e))}
      className="flex min-w-0 cursor-pointer items-center gap-1.5 self-start text-sm leading-5 text-muted-foreground hover:text-foreground"
    >
      <BotAvatar still seed={asker.id} avatar={asker.avatar ?? seededAvatar(asker.id)} className="block size-4 shrink-0" />
      <span className="truncate">{asker.title}</span>
      {asker.machine && <MachineMark machine={asker.machine} />}
    </button>
  );
}

/// Why the agent asked, and the page the value comes from.
function Reason({ reason, url }: { reason: string; url?: string }) {
  return (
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
  );
}

/// A machine in Use from's menu, with its lock: a locked one can't seal.
function HolderItem({ server }: { server: ServerId }) {
  const locked = useVault(server)?.state === "locked";
  return (
    <DropdownMenuRadioItem value={server} disabled={locked} className="gap-2 data-disabled:opacity-100">
      <MachineIcon server={server} className="size-4 shrink-0" />
      <span className={cn("min-w-0 flex-1 truncate", locked && "text-muted-foreground")}>{machineLabel(server)}</span>
      {locked && <LockClosedIcon className="absolute right-2 size-3.5 text-muted-foreground" aria-label="Vault locked" />}
    </DropdownMenuRadioItem>
  );
}

/// A passphrase-style field with its icon inside on the left, and a red
/// mark on the right where what was typed was wrong.
function IconField({
  icon,
  invalid,
  className,
  ...props
}: ComponentProps<typeof PassphraseInput> & { icon: ReactNode; invalid?: boolean }) {
  return (
    <div className={cn("relative min-w-0 flex-1", className)}>
      <span className="pointer-events-none absolute top-1/2 left-2.5 flex -translate-y-1/2 text-muted-foreground [&_svg]:size-3.5">
        {icon}
      </span>
      <PassphraseInput className={cn("pl-8", invalid && "pr-8")} aria-invalid={invalid || undefined} {...props} />
      {invalid && (
        <ExclamationCircleIcon className="pointer-events-none absolute top-1/2 right-2.5 size-4 -translate-y-1/2 text-destructive" aria-hidden />
      )}
    </div>
  );
}

/// A first passphrase in one line: the new one, its repeat, and the card's
/// main button after them, since it is what the passphrase lets go out.
export function NewPassphraseRow({
  value,
  onChange,
  busy,
  children,
}: {
  value: { passphrase: string; repeat: string };
  onChange: (next: { passphrase: string; repeat: string }) => void;
  busy?: boolean;
  children?: ReactNode;
}) {
  const differs = value.repeat !== "" && value.passphrase !== value.repeat;
  return (
    <div className="flex min-w-0 items-center gap-2">
      <IconField
        icon={<LockClosedIcon />}
        aria-label="New vault passphrase"
        placeholder="New passphrase"
        value={value.passphrase}
        busy={busy}
        onChange={(e) => onChange({ ...value, passphrase: e.currentTarget.value })}
      />
      <PassphraseInput
        aria-label="Repeat passphrase"
        placeholder="Repeat"
        className="min-w-0 flex-1"
        value={value.repeat}
        busy={busy}
        aria-invalid={differs || undefined}
        onChange={(e) => onChange({ ...value, repeat: e.currentTarget.value })}
      />
      {children}
    </div>
  );
}

/// A locked vault's passphrase beside the card's main button, for an answer
/// that saves into that vault or reads from it: the answer opens it.
function UnlockRow({
  value,
  onChange,
  wrong,
  busy,
  children,
}: {
  value: string;
  onChange: (next: string) => void;
  wrong: boolean;
  busy?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      <IconField
        icon={<LockClosedIcon />}
        invalid={wrong}
        aria-label="Vault passphrase"
        placeholder="Vault passphrase"
        value={value}
        busy={busy}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      {children}
    </div>
  );
}

/// A filled red button: the vault reset is the one thing a card deletes.
const SOLID_DESTRUCTIVE = "h-8 shrink-0 bg-destructive text-white hover:bg-destructive/90 dark:bg-destructive dark:hover:bg-destructive/90";

/// A card's button is full strength while its field is empty; during a wait
/// that field may be filled, so only the dimming says it is off.
const WAITING = "disabled:opacity-50";

function secretsCount(n: number): string {
  return n === 1 ? "1 secret" : `${n} secrets`;
}

/// Where the card's saved secrets live, as Settings → Vault names it.
function machineOf(sessionId: string): string {
  const server = serverOfSession(sessionId);
  return server === LOCAL ? "this machine" : serverName(server);
}

/// What happens to the value, as the server does it: saved on the machine
/// named, or gone after a day. "Out of chat and logs" and no more: the agent
/// can read it, so it could still print it. `null` says that alone.
function lifeLine(saved: string | false | "some" | null): string {
  const out = "Kept out of chat and logs.";
  if (saved === null) return out;
  if (saved === "some") return `${out} Unsaved ones deleted in 24 hours.`;
  if (saved === false) return `${out} Deleted in 24 hours.`;
  return `${out} Saved on ${saved}.`;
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
  /// The machine Use from reads, where several hold it.
  source: ServerId | null;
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
    source: null,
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
  const holdersOf = useHolders(serverOfSession(sessionId));
  const lockedVault = useLockedVaults(asks.flatMap((a) => holdersOf(a.name)));
  const offeredOf = (ask: SecretRequestedPayload): ServerId | null => {
    if (ask.closest) return null;
    const holders = holdersOf(ask.name).filter((h) => !lockedVault(h));
    return holders.find((h) => h === fieldOf(ask).source) ?? holders[0] ?? null;
  };
  const fromOf = (ask: SecretRequestedPayload): ServerId | null => (!fieldOf(ask).chosePaste ? offeredOf(ask) : null);
  const pastingOf = (ask: SecretRequestedPayload) => fieldOf(ask).pasting && !fromOf(ask);
  const open = asks.filter((a) => !fieldOf(a).declined);
  const pasted = open.filter(pastingOf);
  // A declined row goes out with Share, so every row declined leaves nothing to share.
  const kept = pasted.filter((a) => fieldOf(a).keep || fieldOf(a).auto).length;
  const [newPass, setNewPass] = useState({ passphrase: "", repeat: "" });
  const vault = useVaultPick(sessionId, task);
  const here = useVault(serverOfSession(sessionId));
  const hereUnset = here?.state === "no_passphrase";
  // Each saved row reads where its own ask says: the task's machine, or this one.
  const readers = open.filter((a) => !fieldOf(a).pasting && !fromOf(a));
  const hereLocked = here?.state === "locked" && here.keeper === "passphrase";
  // A locked vault the answer reads a saved one from or saves into: its
  // passphrase goes with Share and opens it.
  const opens =
    readers.some((a) => (a.task?.savedThere ? !!a.task.locked : hereLocked)) || (kept > 0 && vault.locked);
  const [unlockPass, setUnlockPass] = useState("");
  const [wrong, setWrong] = useState(false);
  // A first save on a server vault with no passphrase sets one in the same answer:
  // the picked machine's for a paste, this one's for a saved one read here.
  const needsPassphrase =
    !opens && ((kept > 0 && vault.noPassphrase) || (hereUnset && readers.some((a) => !a.task?.savedThere)));
  const opensThere = readers.some((a) => a.task?.savedThere && a.task.locked) || (kept > 0 && vault.onTask && vault.locked);
  const opening = opensThere && task ? taskVault(serverOfSession(sessionId), task.machineId) : serverOfSession(sessionId);
  const left = useVaultWait(opening);
  const wait = opens ? left : 0;
  const passReady = opens
    ? wait === 0 && unlockPass !== ""
    : !needsPassphrase || passphraseProblem(newPass.passphrase, newPass.repeat) === null;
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
      const passphrase = decline ? null : opens ? unlockPass : needsPassphrase ? newPass.passphrase : null;
      await answerSecretCard("answer_secret_requests", { sessionId, answers, passphrase }, card, declined);
      for (const input of inputs.current.values()) input.value = "";
    } catch (e) {
      if (!decline && opens && String(e).includes("wrong passphrase")) setWrong(true);
      else if (!decline && opens && noteWait(opening, e)) setWrong(false);
      else setError(String(e));
      setSending(null);
    } finally {
      inFlight.current = false;
    }
  };

  const onSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    keepCaret(e.currentTarget);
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
    <ShareButton type="submit" className={cn(wait > 0 && WAITING, className)} disabled={busy || !ready}>
      {sending === "share" ? "Sharing…" : "Share"}
    </ShareButton>
  );

  const picker = (
    <VaultMachinePicker
      sessionId={sessionId}
      task={task}
      choices={vault.choices}
      current={vault.current}
      onPick={vault.pick}
      disabled={busy}
      className="self-start"
    />
  );

  /// The field itself: the masked input, or the saved one it would send.
  const control = (ask: SecretRequestedPayload, id: string) => {
    const field = fieldOf(ask);
    const saved = ask.savedNames ?? [];
    const from = fromOf(ask);
    const offered = offeredOf(ask);
    if (from) {
      const holders = holdersOf(ask.name);
      return (
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {/* Shaped like the field it stands in for, as Use saved is. */}
          {holders.length > 1 ? (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <button
                  type="button"
                  id={id}
                  disabled={busy}
                  aria-label={`Use from ${machineLabel(from)}, or pick another machine`}
                  className={cn(inputClassName, "flex w-68 min-w-0 cursor-pointer items-center gap-1.5 text-left text-sm")}
                >
                  <MachineIcon server={from} className="size-4 shrink-0" />
                  <span className="min-w-0 flex-1 truncate">Use from {machineLabel(from)}</span>
                  <ChevronDown className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start" className="min-w-56">
                <DropdownMenuRadioGroup value={from} onValueChange={(v) => setField(ask, { source: v as ServerId })}>
                  {holders.map((h) => (
                    <HolderItem key={h} server={h} />
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          ) : (
            <div id={id} className={cn(inputClassName, "flex w-68 min-w-0 items-center gap-1.5 text-sm")}>
              <MachineIcon server={from} className="size-4 shrink-0" />
              <span className="min-w-0 flex-1 truncate">Use from {machineLabel(from)}</span>
            </div>
          )}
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
            data-secret-field
            name={`dray-secret-${ask.requestId}`}
            placeholder="Paste the value"
            className="h-8 rounded-lg px-2.5 text-sm leading-[18px] [-webkit-text-security:disc] md:text-sm"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            data-1p-ignore
            data-lpignore="true"
            data-bwignore
            data-form-type="other"
            busy={busy}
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
        <SavedPick id={id} pick={field.pick} many={saved.length > 1} disabled={busy} className="flex-1" onClick={() => setPicking(ask)} />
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
      className={cn("min-w-0 flex-1 truncate text-sm font-medium", declined && "text-muted-foreground line-through")}
    >
      {ask.name}
    </label>
  );
  /// Declines one secret, or takes that back. Either way nothing is sent until
  /// Share, so the agent hears about the whole card in one message.
  const rowDecline = (ask: SecretRequestedPayload, declined: boolean) =>
    declined ? (
      <span className="flex shrink-0 items-center gap-2 text-sm text-muted-foreground">
        Declined
        <Button
          type="button"
          variant="secondary"
          size="xs"
          className="-my-0.5 shrink-0"
          disabled={busy}
          onClick={() => setField(ask, { declined: false })}
        >
          Undo
        </Button>
      </span>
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
                  {fromOf(ask) ? null : pastingOf(ask) ? (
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
                  {/* A row from another machine keeps nothing, so it has no toggles. */}
                  {fromOf(ask) ? null : (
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
      {kept > 0 && (needsPassphrase || opens) && vault.choices.length > 1 && picker}
      {opens ? (
        <UnlockRow
          value={unlockPass}
          wrong={wrong || wait > 0}
          busy={busy}
          onChange={(next) => {
            setUnlockPass(next);
            setWrong(false);
          }}
        >
          {share()}
        </UnlockRow>
      ) : needsPassphrase ? (
        <NewPassphraseRow value={newPass} onChange={setNewPass} busy={busy}>
          {share()}
        </NewPassphraseRow>
      ) : (
        <div className="flex min-w-0 items-center gap-2">
          {share()}
          {kept > 0 && picker}
        </div>
      )}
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
        <div className="flex flex-col gap-2">
          {asker && <AskerRow asker={asker} onOpen={parties.open} />}
          <div className="flex min-w-0 flex-col gap-1">
            <div className="flex items-start gap-3">
              <div className="flex min-w-0 flex-1 items-start gap-1.5">
                <KeyIcon className="my-0.5 size-4 shrink-0" aria-hidden />
                <p className="min-w-0 text-sm leading-5 font-medium wrap-anywhere">{heading ?? `${asks.length} secrets`}</p>
              </div>
              {decline}
            </div>
            <Reason reason={reason} url={url} />
          </div>
        </div>

        <div className="flex flex-col gap-3">
          {body}
          {(error || wait > 0) && (
            <p role="alert" className="text-ui text-destructive wrap-anywhere">
              {wait > 0 ? tooManyTries(wait) : error}
            </p>
          )}
        </div>
      </form>
      <p className="px-[15px] text-ui text-muted-foreground">
        {lifeLine(open.length > 0 && kept === pasted.length && pasted.length === open.length ? vault.current.label : "some")}
      </p>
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
