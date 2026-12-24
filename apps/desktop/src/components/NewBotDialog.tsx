import { useEffect, useRef, useState, type ReactNode } from "react";

import AgentSignIn from "@/components/AgentSignIn";
import BotAvatar from "@/components/BotAvatar";
import { swatchBackground } from "@/components/BotFace";
import { CloudIcon } from "@/components/DrayIcons";
import ServerFilledIcon from "@/components/icons/ServerFilledIcon";
import { FailureLine } from "@/components/ServerUpdateLine";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import PermissionSelector, { offersPermissionModes } from "@/components/composer/PermissionSelector";
import { COLOURS, DEFAULT_AVATAR, SHAPES, colourOf, shapeOf, withColour } from "@/lib/botAvatar";
import { useFaceFinish } from "@/lib/faceFinish";
import { moveBot } from "@/lib/botMove";
import { refreshBots, serverOfBot, useBotWorking } from "@/lib/bots";
import { type SignInAgent, signedIn, startBotMachine, subscribe, useCloudBots } from "@/lib/cloudBots";
import { stanceFor } from "@/lib/permission";
import { cloudBotServer, serverName, useServers } from "@/lib/servers";
import { CLOUD_BOT } from "@/lib/cloud";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type {
  ApprovalPolicy,
  Bot,
  BotAvatar as Avatar,
  Effort,
  Harness,
  ModelId,
  SessionIndexItem,
} from "@/types/events";

/// What the bot's chat runs on, as the composer's picker has it. The stance
/// travels on its own below, since both dialogs own a pick of their own.
export type BotPick = {
  harness: Harness;
  model: ModelId;
  effort: Effort | null;
  fast: boolean;
};

/// Makes a bot — a name, a face, a stance and what it runs on — and starts its
/// chat with the bot speaking first. Its job is told in reply, never in a form.
///
/// Given `editing`, the same dialog filled in with that bot's name, face,
/// stance and server. Its agent is its chat's, not the form's. A different
/// server moves it there (`moveBot`): its data goes, its tasks stay.
export default function NewBotDialog({
  open,
  onOpenChange,
  editing,
  server,
  onServerChange,
  harness,
  defaultPermissionMode,
  picker,
  pick,
  onStarted,
  onMoved,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  editing?: Bot | null;
  /// Where the bot is made and runs: its folder, its chat and its tasks.
  server: ServerId;
  onServerChange: (server: ServerId) => void;
  /// The agent the stance picker filters its modes by. Absent for an edit of
  /// a bot with no chat, whose stance has nowhere to be kept yet.
  harness?: Harness;
  /// The stance the dialog opens on: Auto for a new bot, the chat's for an edit.
  defaultPermissionMode: ApprovalPolicy;
  /// The composer's own agent and model picker, bound to `pick`.
  picker: ReactNode;
  pick: BotPick;
  onStarted: (chat: SessionIndexItem) => void;
  /// An edited bot landed on another server as `bot`.
  onMoved?: (bot: Bot) => void;
}) {
  const [name, setName] = useState("");
  const [avatar, setAvatar] = useState<Avatar>(DEFAULT_AVATAR);
  const finish = useFaceFinish();
  const [permissionMode, setPermissionMode] = useState<ApprovalPolicy>("auto");
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  // A bot already made whose first chat failed to start: a retry starts it
  // again rather than making a second bot beside it.
  const [made, setMade] = useState<Bot | null>(null);
  // The Cloud machine made for this bot, kept so a retry after a failed
  // create uses it rather than making another.
  const [placed, setPlaced] = useState<ServerId | null>(null);
  const { bots: cloud } = useCloudBots(open);
  const working = useBotWorking(editing?.id);
  // Where an edited bot is to run; its own server until the reader picks another.
  const [moveTo, setMoveTo] = useState<ServerId | null>(null);
  // An agent the bot's new machine is not signed in to, asked after a move.
  const [signIn, setSignIn] = useState<{ server: ServerId; agent: SignInAgent; bot: Bot } | null>(null);

  // The stance it opened on, so Save sends one only when the reader moved it:
  // a rename must not write back a stance it merely read.
  const seeded = useRef<ApprovalPolicy | null>(null);

  // Filled in once per opening: refilled on every change, an index update
  // landing mid-edit would put the reader's pick back. One made before there
  // was a pick starts from the default face, since its seeded one has no
  // shape name.
  useEffect(() => {
    if (!open) {
      seeded.current = null;
      return;
    }
    if (seeded.current !== null) return;
    seeded.current = defaultPermissionMode;
    if (editing) {
      setName(editing.name);
      setAvatar(editing.avatar ?? DEFAULT_AVATAR);
    }
    setPermissionMode(defaultPermissionMode);
  }, [open, editing, defaultPermissionMode]);

  const shut = () => {
    onOpenChange(false);
    setName("");
    setAvatar(DEFAULT_AVATAR);
    setError(null);
    setMade(null);
    setPlaced(null);
    setMoveTo(null);
    setSignIn(null);
  };

  // Held open while a save or create is in flight: closed and reopened
  // meanwhile, the old one's finish would close the new opening.
  const close = (next: boolean) => {
    if (next) onOpenChange(true);
    else if (!busy) shut();
  };

  const save = async (bot: Bot) => {
    const at = serverOfBot(bot);
    const stance = harness && stanceFor(harness, permissionMode);
    const moved = stance && seeded.current !== null && stance !== stanceFor(harness, seeded.current);
    await invoke<Bot>("edit_bot", { id: bot.id, name: name.trim(), avatar, ...(moved && { permissionMode: stance }) }, at);
    await refreshBots(at);
  };

  /// The Cloud machine the reader's bots share, the plan bought first where
  /// there is none.
  const cloudMachine = async (): Promise<ServerId> => {
    if (placed) return placed;
    if (!cloud?.plan && !(await subscribe())) throw new Error("No plan yet.");
    const on = await startBotMachine();
    setPlaced(on);
    return on;
  };

  const create = async () => {
    let bot = made;
    if (!bot) {
      const on = server === CLOUD_BOT ? await cloudMachine() : server;
      bot = await invoke<Bot>("create_bot", { name: name.trim(), avatar }, on);
      setMade(bot);
      await refreshBots(on);
    }
    return invoke<SessionIndexItem>(
      "start_bot",
      { id: bot.id, ...pick, permissionMode: stanceFor(pick.harness, permissionMode) },
      serverOfBot(bot),
    );
  };

  const home = editing ? serverOfBot(editing) : null;
  // The server an edit shows: Cloud for the bots' machine, as New bot names it.
  const shownServer = moveTo ?? (home && cloudBotServer(home) ? CLOUD_BOT : home);
  const moving = !!editing && moveTo !== null && moveTo !== (home && cloudBotServer(home) ? CLOUD_BOT : home);

  /// Moves the edited bot, and asks for its agent's sign-in where the new
  /// machine has none. Answers whether the dialog may close.
  const move = async (bot: Bot): Promise<boolean> => {
    const from = serverOfBot(bot);
    const to = moveTo === CLOUD_BOT ? await cloudMachine() : moveTo!;
    const moved = await moveBot(bot, from, to);
    onMoved?.(moved);
    const agent: SignInAgent | null = harness === "claude_code" ? "claude" : harness === "codex" ? "codex" : null;
    if (agent && cloudBotServer(to) && !(await signedIn(to))[agent]) {
      setSignIn({ server: to, agent, bot: moved });
      return false;
    }
    return true;
  };

  const submit = async () => {
    if (!name.trim() || busy || (moving && working)) return;
    setBusy(true);
    try {
      let chat: SessionIndexItem | undefined;
      let done = true;
      if (editing) {
        await save(editing);
        if (moving) done = await move(editing);
      } else chat = await create();
      if (done) shut();
      if (chat) onStarted(chat);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  // A fixed seed for the picker, so the faces differ by shape and colour alone.
  const seed = "new-bot";
  const toCloud = editing ? moving && moveTo === CLOUD_BOT : server === CLOUD_BOT;
  const submitLabel = toCloud && !cloud?.plan && !placed ? `Subscribe · $${(cloud?.priceCents ?? 1200) / 100}/mo` : editing ? (moving ? "Move" : "Save") : "Create";

  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogContent className="max-w-96 gap-5">
        <DialogTitle>{editing ? "Edit bot" : "New bot"}</DialogTitle>

        <BotAvatar seed={seed} avatar={avatar} state="alive" pace={0} className="mx-auto size-24" />

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <Input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Name your bot"
            aria-label="Bot name"
            className="text-center text-ui md:text-ui"
          />
        </form>

        <div role="radiogroup" aria-label="Shape" className="grid grid-cols-5 justify-items-center gap-2">
          {SHAPES.map((shape) => (
            <button
              key={shape}
              type="button"
              role="radio"
              aria-checked={shapeOf(avatar) === shape}
              aria-label={shape}
              onClick={() => setAvatar((a) => ({ ...a, shape }))}
              className={cn(
                "flex size-12 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-muted/60",
                shapeOf(avatar) === shape && "bg-[var(--fill-soft,var(--muted))] hover:bg-[var(--fill-soft,var(--muted))]",
              )}
            >
              <BotAvatar seed={seed} avatar={{ ...avatar, shape }} className="size-9" />
            </button>
          ))}
        </div>

        <div role="radiogroup" aria-label="Colour" className="grid grid-cols-6 justify-items-center gap-2.5">
          {COLOURS.map((colour) => (
            <button
              key={colour.name}
              type="button"
              role="radio"
              aria-checked={colourOf(avatar)?.name === colour.name}
              aria-label={colour.label}
              onClick={() => setAvatar((a) => withColour(a, colour))}
              style={{ background: swatchBackground(colour, finish) }}
              className={cn(
                // White needs an edge on a white sheet.
                "size-7 cursor-pointer rounded-full shadow-[inset_0_0_0_1px_rgb(0_0_0/0.12)] ring-offset-2 ring-offset-popover",
                colourOf(avatar)?.name === colour.name && "ring-2 ring-ring/70",
                // Flat white faces draw black on the light theme, so its swatch does too.
                finish === "flat" && colour.name === "white" && "[[data-mode=light]_&]:bg-[#1f1f1f]!",
              )}
            />
          ))}
        </div>

        <div className="flex flex-wrap items-center justify-center gap-1">
          {editing ? (
            <ServerPicker value={shownServer ?? LOCAL} onChange={setMoveTo} disabled={busy || working} cloud={!!cloud} />
          ) : (
            <>
              {/* Locked from Create on: the bot lives on the server it was
                  made on, and a retry starts that one. */}
              <ServerPicker value={server} onChange={onServerChange} disabled={busy || !!made} cloud={!!cloud} />
              {picker}
            </>
          )}
          {harness && offersPermissionModes(harness) && (
            <PermissionSelector harness={harness} value={permissionMode} onChange={setPermissionMode} />
          )}
        </div>

        <FailureLine error={error} />

        <div className="flex justify-end gap-2">
          <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => close(false)}>
            Cancel
          </Button>
          <Button type="button" size="sm" disabled={!name.trim() || busy || (moving && working)} onClick={() => void submit()}>
            {busy && <Spinner className="size-3.5" />}
            {submitLabel}
          </Button>
        </div>
        {signIn && (
          <AgentSignIn
            server={signIn.server}
            agent={signIn.agent}
            onClose={() => {
              setSignIn(null);
              shut();
            }}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

/// Which server the bot is made on: This Mac and every remote turned on, an
/// unreachable one disabled. Draws nothing with no remote to choose from.
function ServerPicker({
  value,
  onChange,
  disabled,
  cloud,
}: {
  value: ServerId;
  onChange: (server: ServerId) => void;
  disabled: boolean;
  /// Cloud is offered: the reader is signed in, and Cloud for bots is on.
  cloud: boolean;
}) {
  // Every Cloud machine is under Cloud: a task's is no place for a bot, and
  // the bots' own is the Cloud entry.
  const remotes = useServers().filter((s) => s.on && !s.cloud);
  if (remotes.length === 0 && !cloud) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={disabled}
          aria-label="Server"
          className="max-w-40 gap-1.5 px-1.5 text-ui text-muted-foreground"
        >
          {value === CLOUD_BOT ? <CloudIcon className="size-3.5 shrink-0" /> : <ServerFilledIcon className="size-3.5 shrink-0" />}
          <span className="truncate">{value === CLOUD_BOT ? "Cloud" : serverName(value)}</span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-auto max-w-96 min-w-40">
        <DropdownMenuRadioGroup value={value} onValueChange={onChange}>
          {cloud && (
            <DropdownMenuRadioItem value={CLOUD_BOT} className="gap-2 text-ui">
              <CloudIcon className="size-3.5" />
              Cloud
            </DropdownMenuRadioItem>
          )}
          <DropdownMenuRadioItem value={LOCAL} className="text-ui">
            {serverName(LOCAL)}
          </DropdownMenuRadioItem>
          {remotes.map((s) => (
            <DropdownMenuRadioItem key={s.id} value={s.id} disabled={s.status !== "connected"} className="text-ui">
              <span className="truncate">{s.name}</span>
              {s.status !== "connected" && <span className="ml-auto shrink-0 pl-3 opacity-70">disconnected</span>}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
