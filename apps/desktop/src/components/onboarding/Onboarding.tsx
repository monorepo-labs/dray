import { type ReactNode, useEffect, useRef, useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import AgentSignIn from "@/components/AgentSignIn";
import GitHubIcon from "@/components/GitHubIcon";
import WindowControls from "@/components/layout/WindowControls";
import { GateCards, GateTiles } from "@/components/SignInGate";
import { readComposerPrefs } from "@/hooks/useComposerPrefs";
import { writeLocalStorage } from "@/hooks/useLocalStorage";
import { useQuitAtOnce } from "@/hooks/useQuitAtOnce";
import { trackOnboarding } from "@/lib/analytics";
import { DEFAULT_AVATAR } from "@/lib/botAvatar";
import { DEFAULT_MODEL_FOR, isUnsetModel, rememberedModel, usableModel } from "@/lib/model";
import { invoke, LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar, Bot, DrayAccountState, Harness, IntegrationsView, Model, ModelId } from "@/types/events";

import { ColourStep, FaceStep, type HarnessChoice, HarnessStep, NameStep, pickable } from "./BotSteps";
import { FirstTask, type Repo } from "./FirstTask";
import MuteButton from "./MuteButton";
import Welcome, { MUSIC_UP_AT } from "./Welcome";
import { type AgentSetup, type GithubSetup, type SetupState, useAgentSetup, useGithubSetup } from "./agents";
import { askToOpenDrayBot, finishOnboarding, useOnboarding } from "./state";
import { startOnboardingMusic } from "./welcomeSounds";
import "./onboarding.css";

/// How long a finished setup stays on screen before the flow moves on by itself.
const READY_HOLD_MS = 1600;
/// The first card's beat of checking, then the gap between each answer.
const FIRST_REVEAL_MS = 900;
const NEXT_REVEAL_MS = 260;

/// The full-window onboarding: welcome, setup, then the reader makes Dray Bot
/// their own (face, colour, name, agent) and picks its first task (#2190).
/// Drawn like the sign-in gate — black, the site's tiles — since it is the
/// brand's own page rather than the app's. Mounted above the gate, not inside
/// the app, so a new reader meets it before signing in. It ends at the gate,
/// and in Dray Bot's chat once the app is in, the task sent there.
export default function Onboarding() {
  const on = useOnboarding();
  useQuitAtOnce(on);
  if (!on) return null;
  return (
    <Flow
      onStart={(prompt) => {
        finishOnboarding();
        askToOpenDrayBot(prompt);
      }}
    />
  );
}

/// The flow itself, without the once-per-reader check; the onboarding-mute
/// demo mounts it. `onStart` gets the first task picked for the bot, if any.
export function Flow({ onStart, start = "welcome" }: { onStart: (prompt: string | null) => void; start?: Step }) {
  const [step, setStep] = useState<Step>(start);
  // Read here, not handed down by the app, which is not mounted before sign-in.
  // The first read is what makes Dray Bot.
  const [bot, setBot] = useState<Bot>();
  const [avatar, setAvatar] = useState<Avatar>(DEFAULT_AVATAR);
  const [name, setName] = useState("Otto");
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
  const github = useGithubSetup();
  const ready = agents.ready.map((r) => r.harness);
  const harness = useHarnessChoice(step === "harness" ? ready : []);
  // The music starts with the logo and plays to its end, past onboarding.
  useEffect(() => startOnboardingMusic(MUSIC_UP_AT), []);
  // Setup reports its own showing, once it knows what the machine had. The
  // bot's pages report as one step.
  const tracked: Record<Step, "welcome" | "setup" | "bot"> = {
    welcome: "welcome",
    setup: "setup",
    face: "bot",
    colour: "bot",
    name: "bot",
    harness: "bot",
    task: "bot",
  };
  const shown = useRef<string | null>(null);
  useEffect(() => {
    const at = tracked[step];
    if (at === "setup" || shown.current === at) return;
    shown.current = at;
    trackOnboarding(at, "shown");
  }, [step]);
  const leave = (from: "welcome" | "setup", to: Step) => {
    trackOnboarding(from, "done");
    setStep(to);
  };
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
    // One agent: the bot runs on it, on its strong model, without asking.
    if (ready[0]) saveAgent(ready[0], DEFAULT_MODEL_FOR[ready[0]]);
    setStep("task");
  };
  const started = (pick: { prompt: string | null; repo: Repo | null } | null) => {
    trackOnboarding("bot", "done");
    if (pick?.repo?.path) void invoke("add_project", { path: pick.repo.path }, LOCAL).catch(() => {});
    if (pick && bot) {
      const hello = reader ? `Hi ${reader}, I'm ${bot.name}.` : `Hi, I'm ${bot.name}.`;
      const where = pick.repo ? ` You were working on ${pick.repo.name}.` : "";
      void invoke("greet_next", { id: bot.id, messages: [`${hello}${where} What should I start on?`] }, LOCAL)
        .catch(() => {})
        .finally(() => onStart(pick.prompt));
      return;
    }
    onStart(null);
  };
  const botName = bot?.name ?? name;
  return (
    // Above the sign-in gate (1000), which it comes before.
    <div className="fixed inset-0 z-[1010] flex flex-col overflow-hidden bg-black text-white select-none">
      {tracked[step] === "bot" && <GateTiles />}
      <header data-tauri-drag-region="deep" className="relative z-10 flex h-(--titlebar-h,40px) shrink-0 items-center justify-end">
        {step !== "welcome" && <MuteButton />}
        <WindowControls />
      </header>
      {step === "welcome" && <Welcome onNext={() => leave("welcome", "setup")} />}
      {step === "setup" && <Setup agents={agents} github={github} onNext={() => leave("setup", "face")} />}
      {tracked[step] === "bot" && (
        <main key={step} className="relative min-h-0 flex-1">
          {step === "face" && (
            <FaceStep name={reader} avatar={avatar} onChange={setAvatar} onDone={() => setStep("colour")} />
          )}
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
                const { harness: h, model } = harness.choice!;
                saveAgent(h, model);
                setStep("task");
              }}
            />
          )}
          {step === "task" && <FirstTask name={botName} avatar={avatar} onStart={started} />}
        </main>
      )}
    </div>
  );
}

type Step = "welcome" | "setup" | "face" | "colour" | "name" | "harness" | "task";

/// What the bot calls the reader: the Dray account's first name, else the one
/// on their GitHub profile. A profile with no name set answers its login,
/// which nobody goes by unasked, so that reads as none.
function useReaderName(): string | null {
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    void (async () => {
      const account = await invoke<DrayAccountState>("account_state", {}, LOCAL).catch(() => null);
      const own = account?.user?.name.split("@")[0].trim();
      if (own && own.toLowerCase() !== account?.user?.githubLogin?.toLowerCase()) return setName(own.split(/\s+/)[0]);
      const gh = (await invoke<IntegrationsView>("get_integrations", {}, LOCAL).catch(() => null))?.github;
      if (gh && gh.userName.toLowerCase() !== gh.userId.toLowerCase()) setName(gh.userName.trim().split(/\s+/)[0]);
    })();
  }, []);
  return name;
}

/// Writes the bot's agent as the composer's pick, which a new chat starts on.
function saveAgent(harness: Harness, model: ModelId) {
  const prefs = readComposerPrefs();
  const modelByHarness = isUnsetModel(model) ? prefs.modelByHarness : { ...prefs.modelByHarness, [harness]: model };
  writeLocalStorage("ade.composerPrefs", { ...prefs, harness, modelByHarness });
}

/// The harness step's picks: each signed-in agent's models, read once, and
/// the agent, provider and model picked, each starting on the composer's own.
function useHarnessChoice(ready: Harness[]) {
  const [lists, setLists] = useState<Partial<Record<Harness, Model[]>>>({});
  const [harness, setHarness] = useState<Harness | null>(null);
  const [picks, setPicks] = useState<Partial<Record<Harness, { model: ModelId; provider: string | null }>>>({});
  const key = ready.join(",");
  useEffect(() => {
    if (!ready.length) return;
    const prefs = readComposerPrefs();
    setHarness((h) => h ?? (ready.includes(prefs.harness) ? prefs.harness : ready[0]));
    for (const h of ready) {
      void invoke<Model[]>("list_models", { harness: h }, LOCAL)
        .catch(() => [] as Model[])
        .then((list) => {
          setLists((was) => ({ ...was, [h]: list }));
          setPicks((was) => {
            if (was[h]) return was;
            let model = usableModel(list, rememberedModel(prefs.modelByHarness, h), h);
            if (isUnsetModel(model) || !list.some((m) => m.id === model)) model = list.find((m) => !m.secondary)?.id ?? list[0]?.id ?? model;
            return { ...was, [h]: { model, provider: list.find((m) => m.id === model)?.provider ?? null } };
          });
        });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  const choice: HarnessChoice | null = harness
    ? { harness, models: lists[harness], model: picks[harness]?.model ?? DEFAULT_MODEL_FOR[harness], provider: picks[harness]?.provider ?? null }
    : null;
  const pick = (h: Harness, model?: ModelId, provider?: string) => {
    setHarness(h);
    if (!model && !provider) return;
    setPicks((was) => {
      const list = lists[h] ?? [];
      if (model) return { ...was, [h]: { model, provider: list.find((m) => m.id === model)?.provider ?? null } };
      // A new provider takes its first model on the short list.
      const first = pickable({ harness: h, models: list, model: "", provider: provider ?? null }).models[0];
      return { ...was, [h]: { model: first?.id ?? "", provider: provider ?? null } };
    });
  };
  return { choice, pick };
}

/// An agent and `gh`, both required: nothing in Dray runs without an agent, and
/// pull requests, issues and the bot's view of GitHub all go through `gh`. So
/// there is no skip; once both are ready the flow moves on by itself.
function Setup({ agents, github, onNext }: { agents: AgentSetup; github: GithubSetup; onNext: () => void }) {
  const shown = useStagger([...agents.rows.map((r) => r.state), github.state]);
  const ghState = shown[shown.length - 1];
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
        layer="z-[1020]"
      />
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
