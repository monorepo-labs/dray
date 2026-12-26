import { type ReactNode, type RefObject, useEffect, useRef, useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import AgentSignIn from "@/components/AgentSignIn";
import GitHubIcon from "@/components/GitHubIcon";
import WindowControls from "@/components/layout/WindowControls";
import { GateCards, GateTiles } from "@/components/SignInGate";
import { useAgentAccounts } from "@/hooks/useAgentAccounts";
import { readComposerPrefs } from "@/hooks/useComposerPrefs";
import { useQuitAtOnce } from "@/hooks/useQuitAtOnce";
import { trackOnboarding } from "@/lib/analytics";
import { useImportSessions } from "@/lib/importSessions";
import { DEFAULT_AVATAR } from "@/lib/botAvatar";
import { defaultModelFor, FX_PROVIDERS, rememberedModel, UNSET_MODEL, usableModel } from "@/lib/model";
import { readerName } from "@/lib/readerName";
import { byProvider, seedShortlist, shortlist } from "@/lib/starredModels";
import { invoke, LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { Account, BotAvatar as Avatar, Bot, DrayAccountState, Harness, IntegrationsView, Model, ModelId } from "@/types/events";

import { ColourStep, FaceStep, type HarnessChoice, HarnessStep, NameStep } from "./BotSteps";
import { FirstTask, type Repo } from "./FirstTask";
import { ImportStep } from "./ImportStep";
import MuteButton from "./MuteButton";
import Welcome, { MUSIC_UP_AT } from "./Welcome";
import { type AgentSetup, AgentMethodDialog, type GithubSetup, type SetupState, useAgentSetup, useGithubSetup } from "./agents";
import { askToOpenDrayBot, type DrayBotAsk, finishOnboarding, finishSetup, useBotOnboarding, useOnboarding } from "./state";
import { startOnboardingMusic } from "./welcomeSounds";
import "./onboarding.css";

/// How long a finished setup stays on screen before the flow moves on by itself.
const READY_HOLD_MS = 1600;
/// The first card's beat of checking, then the gap between each answer.
const FIRST_REVEAL_MS = 900;
const NEXT_REVEAL_MS = 260;
/// The most models the harness page offers under one provider.
const MODELS_SHOWN = 5;

/// Onboarding's first half, welcome and setup (#1421): mounted above the
/// sign-in gate, not inside the app, so a new reader meets it before signing
/// in. Drawn like the gate — black, the site's tiles — since it is the brand's
/// own page rather than the app's. It ends at the gate.
export default function Onboarding() {
  const on = useOnboarding();
  useQuitAtOnce(on);
  if (!on) return null;
  return <SetupFlow onDone={finishSetup} />;
}

/// Onboarding's second half (#2190): the reader makes Dray Bot their own
/// (face, colour, name, agent) and picks its first task. Mounted beside the
/// app, past the gate, so it greets a signed-in reader by their Dray name. It
/// ends in Dray Bot's chat, the task sent there.
export function BotOnboarding() {
  const on = useBotOnboarding();
  useQuitAtOnce(on);
  if (!on) return null;
  return (
    <BotFlow
      onStart={(ask) => {
        finishOnboarding();
        askToOpenDrayBot(ask);
      }}
    />
  );
}

/// The black page both halves draw on, over everything (the gate is 1000).
/// `held` keeps keys and focus off the app mounted under it.
export function Page({ tiles, held = false, mute = true, children }: { tiles: boolean; held?: boolean; mute?: boolean; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  useHeldKeys(held ? root : null);
  return (
    <div ref={root} tabIndex={-1} className="fixed inset-0 z-[1010] flex flex-col overflow-hidden bg-black text-white outline-none select-none">
      {tiles && <GateTiles />}
      <header data-tauri-drag-region="deep" className="relative z-10 flex h-(--titlebar-h,40px) shrink-0 items-center justify-end">
        {mute && <MuteButton />}
        <WindowControls />
      </header>
      {children}
    </div>
  );
}

/// While the bot's pages cover the app, its shortcuts and composer must not
/// hear a key, and focus the app takes (a composer focusing itself as its
/// session loads) comes back here. A page's own keys listen on `window` in the
/// same capture phase, so stopping propagation leaves them alone.
function useHeldKeys(root: RefObject<HTMLDivElement | null> | null) {
  useEffect(() => {
    if (!root) return;
    const page = root.current;
    if (!page) return;
    // Never re-entered: a focus trap open under the page (a Radix modal) takes
    // focus back from inside `focus()`, and going home again from there
    // recursed until the stack overflowed.
    let homing = false;
    const home = () => {
      if (homing) return;
      homing = true;
      try {
        (page.querySelector<HTMLElement>("input") ?? page).focus();
      } finally {
        homing = false;
      }
    };
    const hold = (e: KeyboardEvent) => {
      e.stopPropagation();
      if (e.target instanceof Node && page.contains(e.target)) return;
      e.preventDefault();
      home();
    };
    const keep = (e: FocusEvent) => {
      if (e.target instanceof Node && !page.contains(e.target)) home();
    };
    if (!page.contains(document.activeElement)) home();
    window.addEventListener("keydown", hold, true);
    document.addEventListener("focusin", keep);
    return () => {
      window.removeEventListener("keydown", hold, true);
      document.removeEventListener("focusin", keep);
    };
  }, [root]);
}

/// Welcome then setup; the onboarding demos mount it too.
export function SetupFlow({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState<"welcome" | "setup">("welcome");
  const agents = useAgentSetup();
  const github = useGithubSetup();
  // The music starts with the logo and plays to its end, past onboarding.
  useEffect(() => startOnboardingMusic(MUSIC_UP_AT), []);
  // Setup reports its own showing, once it knows what the machine had.
  useEffect(() => {
    if (step === "welcome") trackOnboarding("welcome", "shown");
  }, [step]);
  if (step === "welcome")
    return (
      <Page tiles={false} mute={false}>
        <Welcome
          onNext={() => {
            trackOnboarding("welcome", "done");
            setStep("setup");
          }}
        />
      </Page>
    );
  return (
    <Page tiles={false}>
      <Setup
        agents={agents}
        github={github}
        onNext={() => {
          trackOnboarding("setup", "done");
          onDone();
        }}
      />
    </Page>
  );
}

export type BotStep = "face" | "colour" | "name" | "harness" | "import" | "task";

/// Face, colour, name, agent and first task; the onboarding demos mount it
/// too. `onStart` gets the bot's agent and the first task picked, if any.
export function BotFlow({ onStart, start = "face" }: { onStart: (ask: DrayBotAsk) => void; start?: BotStep }) {
  const [step, setStep] = useState<BotStep>(start);
  const [bot, setBot] = useState<Bot>();
  const [avatar, setAvatar] = useState<Avatar>(DEFAULT_AVATAR);
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState<string | null>(null);
  useEffect(() => {
    invoke<Bot[]>("list_bots", {}, LOCAL)
      .then((bots) => {
        const found = bots.find((b) => b.welcome) ?? bots[0];
        setBot(found);
        if (found?.avatar) setAvatar(found.avatar);
      })
      .catch(() => {});
  }, []);
  const reader = useReaderName();
  const agents = useAgentSetup();
  const ready = agents.ready.map((r) => r.harness);
  const harness = useHarnessChoice(step === "harness" ? ready : []);
  const [agent, setAgent] = useState<DrayBotAsk["agent"]>(null);
  // Scanned from the start, so the offer is ready by the time it comes up.
  const imports = useImportSessions();
  const afterAgent = (): BotStep => (imports.projects?.length ? "import" : "task");
  useEffect(() => trackOnboarding("bot", "shown"), []);
  useEffect(() => {
    if (step === "import") trackOnboarding("import", "shown");
  }, [step]);
  const named = async () => {
    const picked = name.trim();
    if (!picked) return;
    if (bot && (picked !== bot.name || JSON.stringify(avatar) !== JSON.stringify(bot.avatar))) {
      try {
        setBot(await invoke<Bot>("edit_bot", { id: bot.id, name: picked, avatar, permissionMode: null }, LOCAL));
      } catch (e) {
        setNameError(String(e));
        return;
      }
    }
    setNameError(null);
    if (ready.length > 1) return setStep("harness");
    // One agent: the bot runs on it, on the model the composer would pick, without asking.
    if (ready[0]) setAgent({ harness: ready[0], model: rememberedModel(readComposerPrefs().modelByHarness, ready[0]) });
    setStep(afterAgent());
  };
  const started = (pick: { prompt: string | null; repo: Repo | null } | null) => {
    trackOnboarding("bot", "done");
    if (pick?.repo?.path) void invoke("add_project", { path: pick.repo.path }, LOCAL).catch(() => {});
    // Not now greets too: the bot's stock welcome asks for a name the reader already gave.
    if (bot) {
      const hello = reader ? `Hi ${reader}, I'm ${bot.name}.` : `Hi, I'm ${bot.name}.`;
      const where = pick?.repo ? ` You were working on ${pick.repo.name}.` : "";
      void invoke("greet_next", { id: bot.id, messages: [`${hello}${where} What should I start on?`] }, LOCAL)
        .catch(() => {})
        .finally(() => onStart({ prompt: pick?.prompt ?? null, agent }));
      return;
    }
    onStart({ prompt: null, agent });
  };
  const botName = bot?.name ?? name;
  return (
    <Page tiles held>
      <main key={step} className="relative min-h-0 flex-1 overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable_both-edges]">
        {step === "face" && <FaceStep name={reader} avatar={avatar} onChange={setAvatar} onDone={() => setStep("colour")} />}
        {step === "colour" && <ColourStep avatar={avatar} onChange={setAvatar} onDone={() => setStep("name")} />}
        {step === "name" && (
          <NameStep
            avatar={avatar}
            name={name}
            error={nameError}
            onChange={(next) => {
              setName(next);
              setNameError(null);
            }}
            onDone={() => void named()}
          />
        )}
        {step === "harness" && harness.choice && (
          <HarnessStep
            name={botName}
            avatar={avatar}
            harnesses={ready}
            choice={harness.choice}
            onChange={harness.pick}
            onDone={() => {
              if (harness.busy) return;
              setAgent({ harness: harness.choice!.harness, model: harness.choice!.model });
              setStep(afterAgent());
            }}
          />
        )}
        {step === "import" && (
          <ImportStep
            avatar={avatar}
            imports={imports}
            onDone={(imported) => {
              trackOnboarding("import", "done");
              // Imported work is the first thing to carry on, so the bot's chat
              // opens on it rather than asking what to start.
              if (imported > 0) started(null);
              else setStep("task");
            }}
          />
        )}
        {step === "task" && <FirstTask name={botName} avatar={avatar} onStart={started} />}
      </main>
    </Page>
  );
}

/// What the bot calls the reader; see [`readerName`].
function useReaderName(): string | null {
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    void (async () => {
      const account = await invoke<DrayAccountState>("account_state", {}, LOCAL).catch(() => null);
      const gh = account?.user ? null : (await invoke<IntegrationsView>("get_integrations", {}, LOCAL).catch(() => null))?.github;
      setName(readerName(account?.user ?? null, gh ?? null));
    })();
  }, []);
  return name;
}

/// The harness page's picks, read the way the composer's picker reads them:
/// each signed-in agent's list, its shortlist of starred models (seeded as the
/// composer seeds it), the model the composer would open on, and on fx its
/// providers, switched with `fx provider`.
function useHarnessChoice(ready: Harness[]) {
  const [lists, setLists] = useState<Partial<Record<Harness, Model[]>>>({});
  const [stars, setStars] = useState<Partial<Record<Harness, ModelId[]>>>({});
  const [harness, setHarness] = useState<Harness | null>(null);
  const [picks, setPicks] = useState<Partial<Record<Harness, ModelId>>>({});
  const [fxProvider, setFxProvider] = useState<string | null>(null);
  const [fxBusy, setFxBusy] = useState(false);
  const fxSwitch = useRef(0);
  const { agents: agentAccounts } = useAgentAccounts("", LOCAL);
  const read =(h: Harness, then?: (list: Model[], starred: ModelId[]) => void) =>
    invoke<Model[]>("list_models", { harness: h }, LOCAL)
      .catch(() => [] as Model[])
      .then((list) => {
        const starred = seedShortlist(h, list);
        setLists((was) => ({ ...was, [h]: list }));
        setStars((was) => ({ ...was, [h]: starred }));
        then?.(list, starred);
      });
  const key = ready.join(",");
  useEffect(() => {
    if (!ready.length) return;
    const prefs = readComposerPrefs();
    setHarness((h) => h ?? (ready.includes(prefs.harness) ? prefs.harness : ready[0]));
    for (const h of ready)
      void read(h, (list) =>
        setPicks((was) => (was[h] ? was : { ...was, [h]: usableModel(list, rememberedModel(prefs.modelByHarness, h), h) })),
      );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  let choice: HarnessChoice | null = null;
  if (harness) {
    const list = lists[harness] ?? [];
    const model = picks[harness] ?? defaultModelFor(harness);
    const providers = harness === "fx" ? FX_PROVIDERS.map((p) => p.id) : byProvider(list).map((g) => g.provider);
    const provider =
      harness === "fx" ? (fxProvider ?? list[0]?.provider ?? null) : (list.find((m) => m.id === model)?.provider ?? providers[0] ?? null);
    const accounts = agentAccounts?.find((a) => a.harness === harness)?.accounts ?? [];
    const names = Object.fromEntries(providers.map((p) => [p, providerName(harness, p, accounts.find((a) => a.provider === p))]));
    choice = { harness, model, provider, providers, names, models: offered(list, stars[harness] ?? [], model, provider) };
  }

  const pick = (h: Harness, model?: ModelId, provider?: string) => {
    setHarness(h);
    if (model) return setPicks((was) => ({ ...was, [h]: model }));
    if (!provider) return;
    // A new provider takes the first model its shortlist offers.
    const first = (list: Model[], starred: ModelId[]) => offered(list, starred, UNSET_MODEL, provider)[0]?.id ?? UNSET_MODEL;
    if (h !== "fx") return setPicks((was) => ({ ...was, [h]: first(lists[h] ?? [], stars[h] ?? []) }));
    // Each switch numbered: a slower earlier one must not land over a later
    // pick, and Done waits for the current one's model.
    const seq = ++fxSwitch.current;
    const current = () => seq === fxSwitch.current;
    setFxProvider(provider);
    setFxBusy(true);
    void invoke("set_fx_provider", { provider }, LOCAL)
      .then(async () => {
        const list = await invoke<Model[]>("list_models", { harness: "fx" }, LOCAL).catch(() => [] as Model[]);
        if (!current()) return;
        const starred = seedShortlist("fx", list);
        setLists((was) => ({ ...was, fx: list }));
        setStars((was) => ({ ...was, fx: starred }));
        setPicks((was) => ({ ...was, fx: first(list, starred) }));
      })
      .catch(() => current() && setFxProvider(null))
      .finally(() => current() && setFxBusy(false));
  };
  return { choice, pick, busy: fxBusy && harness === "fx" };
}

/// Subscriptions a provider segment names by product, as R3 · 4c and 4d do.
const SUBSCRIPTIONS: Record<string, string> = { "openai-codex": "ChatGPT", anthropic: "Claude", opencode: "OpenCode Go" };

/// A provider segment's words: fx's own name for its providers, the product
/// for a subscription, "<name> key" for one signed in by API key.
function providerName(harness: Harness, provider: string, account: Account | undefined): { label: string; key: boolean } {
  if (harness === "fx") return { label: FX_PROVIDERS.find((p) => p.id === provider)?.label ?? provider, key: false };
  const key = /key/i.test(account?.authType ?? "");
  if (!key && SUBSCRIPTIONS[provider]) return { label: SUBSCRIPTIONS[provider], key };
  const label = account?.label ?? provider;
  return { label: key ? `${label} key` : label, key };
}

/// The models the harness page offers under `provider`: the composer's
/// shortlist, or where nothing there is starred (pi and OpenCode seed none),
/// the provider's first few.
function offered(list: Model[], starred: ModelId[], current: ModelId, provider: string | null): Model[] {
  const own = list.filter((m) => !provider || m.provider === provider);
  const short = shortlist(own, starred, current);
  return (short.length ? short : own).slice(0, MODELS_SHOWN);
}

/// An agent and `gh`, both required: nothing in Dray runs without an agent, and
/// pull requests, issues and the bot's view of GitHub all go through `gh`. So
/// there is no skip; once both are ready the flow moves on by itself.
export function Setup({ agents, github, onNext }: { agents: AgentSetup; github: GithubSetup; onNext: () => void }) {
  const shown = useStagger(agents.rows.map((r) => r.state));
  // GitHub is a card of its own rather than one of the agents, so it answers
  // with the first of them instead of waiting its turn after the last.
  const ghState = shown[0] === "checking" ? "checking" : github.state;
  // What the machine had when setup first answered: why a reader stalls here
  // reads off this.
  const reported = useRef(false);
  const looked = agents.rows.every((r) => r.state !== "checking") && github.state !== "checking";
  useEffect(() => {
    if (!looked || reported.current) return;
    reported.current = true;
    trackOnboarding("setup", "shown", {
      agentsInstalled: agents.rows.filter((r) => r.state !== "install").length,
      agentsSignedIn: agents.ready.length,
      gh: github.state === "install" ? "missing" : github.state === "ready" ? "ready" : "signed_out",
    });
  }, [looked, agents, github.state]);
  const done = shown.every((s) => s !== "checking") && agents.ready.length > 0 && ghState === "ready";
  const next = useRef(onNext);
  next.current = onNext;
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => next.current(), READY_HOLD_MS);
    return () => clearTimeout(timer);
  }, [done]);

  return (
    <main className="relative flex flex-1 items-center justify-center px-10 pb-16">
      <div className="flex w-full max-w-[1040px] flex-col">
        <h1 className="ob-in mb-10 text-[36px] leading-10 font-light tracking-[-0.03em]">
          Set up an agent, <span className="text-white/40">one is enough,</span> and GitHub too.
        </h1>
        <div className="ob-in flex flex-col gap-[2px]" style={{ animationDelay: "80ms" }}>
          <GateCards>
            {agents.rows.map((row, i) => (
              <SetupCard
                key={row.harness}
                icon={<AgentIcon harness={row.harness} className="size-8 text-white/90" />}
                label={row.label}
                state={shown[i]}
                error={row.error}
                onAct={() => agents.act(row.harness)}
              />
            ))}
          </GateCards>
          <SetupCard
            wide
            icon={<GitHubIcon className="size-8 text-white/90" />}
            label="GitHub CLI"
            state={ghState}
            error={github.error}
            onAct={github.act}
          />
        </div>
      </div>
      <AgentSignIn
        server={LOCAL}
        agent={github.signingIn ? "gh" : null}
        onClose={github.closeSignIn}
        onFail={github.signInFailed}
        layer="z-[1020]"
      />
      <AgentMethodDialog setup={agents} layer="z-[1020]" />
    </main>
  );
}

/// Each card reads "checking" for a beat, then its answer lands one card after
/// another, so the reader sees the machine being looked over even when every
/// answer was already in. A card still checking holds the ones after it.
function useStagger(states: SetupState[]): SetupState[] {
  const [shown, setShown] = useState(0);
  const waiting = shown < states.length && states[shown] === "checking";
  useEffect(() => {
    if (shown >= states.length || waiting) return;
    const timer = setTimeout(() => setShown((n) => n + 1), shown === 0 ? FIRST_REVEAL_MS : NEXT_REVEAL_MS);
    return () => clearTimeout(timer);
  }, [shown, waiting, states.length]);
  return states.map((s, i) => (i < shown ? s : "checking"));
}

const DETAIL: Record<SetupState, string> = {
  checking: "Checking…",
  ready: "Ready",
  signin: "Sign in",
  install: "Install",
  installing: "Installing…",
  signing: "Finish signing in",
  failed: "Install by hand",
};

/// The gate's card, with the state in the corner where the gate puts its
/// arrow. `wide` lays a lone card out in a row, icon first, for GitHub.
function SetupCard({
  icon,
  label,
  state,
  error,
  wide = false,
  onAct,
}: {
  icon: ReactNode;
  label: string;
  state: SetupState;
  error: string | null;
  wide?: boolean;
  onAct: () => void;
}) {
  const actionable = state === "install" || state === "signin" || state === "signing" || state === "failed";
  const Tag = actionable ? "button" : "div";
  const text = (
    <span className="flex min-w-0 flex-col gap-0.5">
      <span className="text-[17px] leading-6 tracking-[-0.01em] break-words text-white/80">{label}</span>
      <span className={cn("text-[13px] leading-[18px]", actionable ? "text-white/70" : "text-white/40")}>{DETAIL[state]}</span>
    </span>
  );
  return (
    <Tag
      type={actionable ? "button" : undefined}
      onClick={actionable ? onAct : undefined}
      title={state === "failed" ? (error ?? undefined) : undefined}
      className={cn(
        "flex min-w-0 flex-1 basis-0 bg-[#1C1C1C] p-6 text-left",
        wide ? "h-[96px] items-center gap-5" : "h-[190px] flex-col justify-between",
        actionable && "cursor-pointer outline-none transition-colors hover:bg-[#242424] focus-visible:bg-[#242424] focus-visible:ring-1 focus-visible:ring-white/40",
      )}
    >
      {wide ? (
        <>
          {icon}
          <span className="flex-1">{text}</span>
          <Corner state={state} />
        </>
      ) : (
        <>
          <span className="flex items-start justify-between">
            {icon}
            <Corner state={state} />
          </span>
          {text}
        </>
      )}
    </Tag>
  );
}

/// A tick for ready, a spinner while something runs, the gate's arrow on a
/// card that does something.
function Corner({ state }: { state: SetupState }) {
  if (state === "ready")
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" className="shrink-0 animate-in fade-in zoom-in-50 duration-300" aria-hidden>
        <path d="M4.5 12.5 9.5 17.5 19.5 6.5" fill="none" stroke="#FFFFFFE6" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  if (state === "checking" || state === "installing" || state === "signing")
    return (
      <svg width="20" height="20" viewBox="0 0 24 24" className="shrink-0 animate-spin" aria-hidden>
        <circle cx="12" cy="12" r="9" fill="none" stroke="#FFFFFF33" strokeWidth="2" />
        <path d="M21 12a9 9 0 0 0-9-9" fill="none" stroke="#FFFFFFE6" strokeWidth="2" strokeLinecap="square" />
      </svg>
    );
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" className="shrink-0" aria-hidden>
      <path d="M7 17 17 7M7 7h10v10" fill="none" stroke="#FFFFFF66" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
