import { Check, Plus } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

import AgentIcon from "@/components/AgentIcon";
import AgentSignIn from "@/components/AgentSignIn";
import BotAvatar from "@/components/BotAvatar";
import { CloudIcon, LaptopIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import AddAgentMenu, { moreAgentsOn } from "@/components/settings/AddAgentMenu";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { useLocalStorage } from "@/hooks/useLocalStorage";
import { DEFAULT_AVATAR } from "@/lib/botAvatar";
import { moveBot } from "@/lib/botMove";
import { botChat, refreshBots, serverOfBot, useBots, useBotWorking } from "@/lib/bots";
import { type SignInAgent, signedIn, signInOf, startBotMachine } from "@/lib/cloudBots";
import { agentLabel, defaultModelFor, HARNESS_ORDER, usableModel } from "@/lib/model";
import { stanceFor } from "@/lib/permission";
import { serverName, useServers } from "@/lib/servers";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { Bot, Harness, Model, SessionIndexItem } from "@/types/events";

export const CLOUD_BOT_NAME = "Cloud Bot";

/// Settings › Cloud once the plan is bought and no bot lives on Cloud yet
/// (Paper, "Cloud setup · A" with Step 3 as "A3b-1"): the machine, made the
/// moment the plan shows, then one agent's sign-in, GitHub's or a skip, and
/// a bot made or moved there, whose chat opens.
export default function CloudBotsSetup({
  onOpenChat,
  onAdding,
}: {
  onOpenChat: (chat: SessionIndexItem) => void;
  /// Whether step 3 is making or moving a bot, so the page keeps the steps up
  /// until its chat opens, or for as long as it could not.
  onAdding: (adding: boolean) => void;
}) {
  const machine = useServers().find((s) => s.cloudBot);
  const ready = machine?.status === "connected";
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);

  // Made, or woken, as soon as the page sees a plan with no machine up: the
  // first sign-in needs it, and it takes a minute.
  const asked = useRef(false);
  const start = useCallback(() => {
    asked.current = true;
    setStartError(null);
    setStarting(true);
    startBotMachine()
      // Answered once connected: a later pause, which every idle bot machine
      // takes, is woken again the next time the page sees it down.
      .then(() => (asked.current = false))
      .catch((e) => setStartError(String(e)))
      .finally(() => setStarting(false));
  }, []);
  useEffect(() => {
    if (!ready && !asked.current) start();
  }, [ready, start]);

  const [who, setWho] = useState<Record<SignInAgent, string | null> | null>(null);
  const read = useCallback(() => {
    if (machine && ready) void signedIn(machine.id).then(setWho);
  }, [machine, ready]);
  useEffect(read, [read]);

  const [ghSkipped, setGhSkipped] = useLocalStorage(`dray.cloudSetup.ghSkipped`, false);
  const [open, setOpen] = useState<SignInAgent | null>(null);

  // The first agent signed in there, in the picker's order: what a new bot's
  // chat runs on.
  const agent = (who && HARNESS_ORDER.find((h) => !!who[signInOf(h)])) ?? null;
  const ghDone = !!who?.gh || ghSkipped;

  return (
    <SettingsSection title="Set up">
      <SettingsCard>
        <CardRow
          icon={
            <IconTile status={ready ? "connected" : null}>
              <CloudIcon />
            </IconTile>
          }
          title="Cloud machine"
          detail="2 vCPU · 4 GB · 20 GB"
        >
          {!ready &&
            (startError && !starting ? (
              <Button variant="outline" size="sm" onClick={start}>
                Retry
              </Button>
            ) : (
              <span className="flex items-center gap-1.5 px-2 text-ui text-muted-foreground">
                <Spinner className="size-3.5" />
                Starting
              </span>
            ))}
        </CardRow>

        <CardRow
          icon={<Step n={1} state={agent ? "done" : "active"} />}
          title="Sign in to an agent"
          detail={
            agent && (
              <span className="flex items-center gap-1">
                <AgentIcon harness={agent} brand className="size-3" />
                {`${agentLabel(agent)} · ${who?.[signInOf(agent)]}`}
              </span>
            )
          }
        >
          {!agent && (
            <>
              <Button variant="outline" size="sm" disabled={!ready || !who} onClick={() => setOpen("claude")}>
                <AgentIcon harness="claude_code" brand className="size-3.5" />
                Claude Code
              </Button>
              <Button variant="outline" size="sm" disabled={!ready || !who} onClick={() => setOpen("codex")}>
                <AgentIcon harness="codex" brand className="size-3.5" />
                Codex
              </Button>
              <AddAgentMenu agents={moreAgentsOn(machine)} onPick={setOpen} label="More" variant="secondary" disabled={!ready || !who} />
            </>
          )}
        </CardRow>

        <CardRow
          icon={<Step n={2} state={who?.gh ? "done" : ghSkipped ? "skipped" : agent ? "active" : "waiting"} />}
          title="Sign in to GitHub"
          dim={!agent && !ghDone}
          detail={who?.gh ?? (ghSkipped ? "Skipped" : undefined)}
        >
          {agent && !who?.gh && (
            <>
              {ghSkipped ? (
                <Button variant="ghost" size="sm" className="text-muted-foreground" onClick={() => setOpen("gh")}>
                  Sign in
                </Button>
              ) : (
                <>
                  <Button variant="ghost" size="sm" className="text-muted-foreground" onClick={() => setGhSkipped(true)}>
                    Skip
                  </Button>
                  <Button variant="outline" size="sm" onClick={() => setOpen("gh")}>
                    <GitHubIcon className="size-3.5" />
                    Sign in
                  </Button>
                </>
              )}
            </>
          )}
        </CardRow>

        {agent && ghDone && machine ? (
          <AddBot cloud={machine.id} harness={agent} onOpenChat={onOpenChat} onAdding={onAdding} />
        ) : (
          <CardRow icon={<Step n={3} state="waiting" />} title="Add a bot" dim />
        )}

        {machine && (
          <AgentSignIn
            server={machine.id}
            agent={open}
            onClose={(done) => {
              setOpen(null);
              if (done) read();
            }}
          />
        )}
      </SettingsCard>
      {startError && !starting && <p className="px-1 text-ui break-words text-destructive">{startError}</p>}
    </SettingsSection>
  );
}

type StepState = "waiting" | "active" | "done" | "skipped";

/// A step's state where a row's tile sits: its number, dark once it is the
/// one to do, then a check or a skip.
function Step({ n, state }: { n: number; state: StepState }) {
  return (
    <span className="flex size-8 shrink-0 items-center justify-center" aria-label={`Step ${n}, ${state}`}>
      {state === "done" ? (
        <span className="flex size-5 items-center justify-center rounded-full bg-accent-add text-white">
          <Check className="size-3" strokeWidth={3} />
        </span>
      ) : state === "skipped" ? (
        <span className="flex size-5 items-center justify-center rounded-full bg-foreground/10 text-muted-foreground">
          <SkipGlyph />
        </span>
      ) : (
        <span
          className={cn(
            "flex size-5 items-center justify-center rounded-full text-[11px] font-semibold",
            state === "active" ? "bg-foreground text-background" : "border-[1.5px] border-foreground/15 text-muted-foreground",
          )}
        >
          {n}
        </span>
      )}
    </span>
  );
}

function SkipGlyph() {
  return (
    <svg viewBox="0 0 20 20" className="size-3" aria-hidden>
      <path d="m6 5 4.5 5L6 15M14 5v10" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/// Step 3: a new bot named Cloud Bot, or one of This Mac's moved over. The
/// pick is a raised tile; one button does it and opens the bot's chat.
function AddBot({
  cloud,
  harness,
  onOpenChat,
  onAdding,
}: {
  cloud: ServerId;
  harness: Harness;
  onOpenChat: (chat: SessionIndexItem) => void;
  onAdding: (adding: boolean) => void;
}) {
  const local = useBots().filter((b) => serverOfBot(b) === LOCAL);
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A bot on Cloud whose chat would not start, so trying again only opens it.
  const [made, setMade] = useState<Bot | null>(null);
  const bot = local.find((b) => b.id === picked) ?? null;
  const working = useBotWorking(bot?.id);

  const go = async () => {
    setBusy(true);
    onAdding(true);
    setError(null);
    let there = made;
    try {
      there ??= bot ? await moveBot(bot, LOCAL, cloud) : await createHere(cloud);
      onOpenChat(await openChat(there, cloud, harness));
      onAdding(false);
    } catch (e) {
      setMade(there);
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <CardRow
      icon={<Step n={3} state="active" />}
      title="Add a bot"
      below={
        <>
          {!made && (
            <div role="radiogroup" aria-label="Bot" className="grid grid-cols-3 gap-2">
              <Tile picked={!bot} onPick={() => setPicked(null)} name={CLOUD_BOT_NAME} where="New">
                <span className="flex size-6 items-center justify-center rounded-full border-[1.5px] border-dashed border-foreground/25 text-muted-foreground">
                  <Plus className="size-3" strokeWidth={2.4} />
                </span>
              </Tile>
              {local.map((b) => (
                <Tile key={b.id} picked={b.id === picked} onPick={() => setPicked(b.id)} name={b.name} where={serverName(LOCAL)} here>
                  <BotAvatar seed={b.id} avatar={b.avatar ?? undefined} still className="size-6" />
                </Tile>
              ))}
            </div>
          )}
          {error && <p className="text-ui break-words text-destructive">{error}</p>}
        </>
      }
    >
      <Button size="sm" disabled={busy || working} onClick={() => void go()}>
        {busy && <Spinner className="size-3.5" />}
        {made ? "Try again" : bot ? `Move ${bot.name}` : `Create ${CLOUD_BOT_NAME}`}
      </Button>
    </CardRow>
  );
}

function Tile({
  picked,
  onPick,
  name,
  where,
  here,
  children,
}: {
  picked: boolean;
  onPick: () => void;
  name: string;
  where: string;
  here?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={picked}
      onClick={onPick}
      className={cn(
        "relative flex cursor-pointer flex-col gap-2 rounded-xl p-3 text-left transition-[background-color,box-shadow]",
        picked
          ? "bg-popover shadow-[0_2px_8px_rgb(0_0_0/0.08),0_0_0_1px_rgb(0_0_0/0.06)]"
          : "bg-foreground/[0.04] hover:bg-foreground/[0.07]",
      )}
    >
      {children}
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="truncate text-ui font-medium text-foreground">{name}</span>
        <span className="flex items-center gap-1 text-xs text-muted-foreground">
          {here && <LaptopIcon className="size-3" />}
          {where}
        </span>
      </span>
      {picked && (
        <span className="absolute top-3 right-3 flex size-4 items-center justify-center rounded-full bg-foreground text-background">
          <Check className="size-2.5" strokeWidth={3.5} />
        </span>
      )}
    </button>
  );
}

/// Makes Cloud Bot on the machine.
async function createHere(cloud: ServerId): Promise<Bot> {
  const bot = await invoke<Bot>("create_bot", { name: CLOUD_BOT_NAME, avatar: DEFAULT_AVATAR }, cloud);
  await refreshBots(cloud);
  return bot;
}

/// A bot's chat on the machine, or a new one where it has none.
async function openChat(bot: Bot, cloud: ServerId, harness: Harness): Promise<SessionIndexItem> {
  // Read from the machine itself: this app's index hears of the moved chat
  // on its own time, and a chat looked up there too soon starts a second one.
  const items = await invoke<SessionIndexItem[]>("list_session_index_items", { archived: false }, cloud);
  return botChat(items, bot).at(-1) ?? startChat(bot, cloud, harness);
}

/// The chat's model is asked of the machine: what an agent serves depends on
/// the account signed in there, and Codex on a ChatGPT login refuses the API's
/// default outright.
async function startChat(bot: Bot, cloud: ServerId, harness: Harness): Promise<SessionIndexItem> {
  const models = await invoke<Model[]>("list_models", { harness }, cloud).catch(() => [] as Model[]);
  const model = usableModel(models, defaultModelFor(harness), harness);
  return invoke<SessionIndexItem>(
    "start_bot",
    { id: bot.id, harness, model, effort: null, fast: false, permissionMode: stanceFor(harness, "auto") },
    cloud,
  );
}
