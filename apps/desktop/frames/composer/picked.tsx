import { useEffect, useRef, useState, type ReactNode } from "react";
import { BorderBeam } from "border-beam";
import { Check, ChevronDown, FileText, Plus, X } from "lucide-react";

import AgentIcon from "@/components/AgentIcon";
import ContextMeter from "@/components/composer/ContextMeter";
import DictateControl from "@/components/composer/DictateControl";
import SendButton from "@/components/composer/SendButton";
import TaskStatus from "@/components/composer/TaskStatus";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "hLQ1H", title: "Picked · today + attach in + beam", width: 880, status: "final", after: "AKuiG" };

const cn = (...c: (string | false | undefined)[]) => c.filter(Boolean).join(" ");

/// A made-up voice: syllables riding a slow phrase envelope, and the seconds
/// since the recording began.
function useFakeRecording() {
  const [level, setLevel] = useState(0);
  const [secs, setSecs] = useState(7);
  useEffect(() => {
    const start = performance.now();
    const id = setInterval(() => {
      const t = performance.now() / 1000;
      const phrase = Math.max(0, Math.sin(t * 0.9)) ** 0.6;
      const syllable = 0.5 + 0.5 * Math.sin(t * 11 + Math.sin(t * 3) * 2);
      setLevel(phrase * syllable * (0.55 + Math.random() * 0.45));
      setSecs(7 + Math.floor((performance.now() - start) / 1000));
    }, 50);
    return () => clearInterval(id);
  }, []);
  return { level, secs };
}

/// The mode the canvas renders in, read off `<html class="dark">` the way the
/// app's theme store writes it; AgentBeam reads `useTheme` for the same thing.
function useMode(): "dark" | "light" {
  const read = (): "dark" | "light" => (document.documentElement.classList.contains("dark") ? "dark" : "light");
  const [mode, setMode] = useState(read);
  useEffect(() => {
    const o = new MutationObserver(() => setMode(read()));
    o.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => o.disconnect();
  }, []);
  return mode;
}

/// AgentBeam's beam (same package, `line` preset, bottom-edge mask), held
/// still at the card's centre and driven by the voice instead of travelling:
/// louder is brighter, quiet fades to a faint line.
///
/// The package animates its beam through registered custom properties
/// (`--beam-x-<id>`, `-w-`, `-h-`, `-opacity-`…) from its own keyframes, so
/// `animation: none` stops the travel and a frame loop writes those properties
/// straight onto the element: no React render per frame, and the package's
/// colours, hue drift and bloom stay exactly as on a tab. Smoothed like
/// AudioVisualizer (fast attack, slow release), so a syllable reaches the light
/// at once and a pause lets it sink rather than blink out; stopping is the same
/// release, which is the fade-out.
///
/// Height stays the package's own: `-h-` moves only inside the range its
/// breathe keyframes use. Width is not: the package sizes the light in fixed
/// px, so it is laid out at 1/STRETCH of the card and scaled back up from the
/// left, which widens it while its position, a percentage, still means the
/// centre. The masks sit on the unscaled wrapper so the corner inset stays in
/// real px.
const STRETCH = 2.6;

function RecordingBeam({ active, level }: { active: boolean; level: number }) {
  const mode = useMode();
  const el = useRef<HTMLDivElement>(null);
  const target = useRef(0);
  target.current = active ? Math.min(1, level * 1.6) : 0;

  useEffect(() => {
    let v = 0;
    let raf = 0;
    const step = () => {
      const t = target.current;
      v = t > v ? v + (t - v) * 0.5 : v + (t - v) * 0.08;
      const node = el.current;
      const id = node?.dataset.beam;
      if (node && id) {
        const set = (k: string, x: number) => node.style.setProperty(`--beam-${k}-${id}`, x.toFixed(3));
        set("x", 0.5);
        set("edge", 1);
        set("spike", 1);
        set("spike2", 1);
        set("opacity", 0.12 + v * 0.88);
        set("w", 1.1 + v * 0.7);
        set("h", 0.8 + v * 0.5);
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, []);

  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-0 overflow-hidden rounded-2xl"
      style={{
        maskImage:
          "linear-gradient(to top, #000 40%, transparent 85%), linear-gradient(to right, transparent 14px, #000 22px, #000 calc(100% - 22px), transparent calc(100% - 14px))",
        maskComposite: "intersect",
        WebkitMaskComposite: "source-in",
        // Gone while idle rather than drawn at the faint floor.
        opacity: active ? 1 : 0,
        transition: "opacity 400ms ease",
      }}
    >
      <BorderBeam
        ref={el}
        size="line"
        theme={mode}
        active
        borderRadius={16}
        brightness={2.2}
        glowSize={1.3}
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          height: "100%",
          width: `${100 / STRETCH}%`,
          transform: `scaleX(${STRETCH})`,
          transformOrigin: "left",
          animation: "none",
        }}
      >
        <span />
      </BorderBeam>
    </div>
  );
}

/// The recording light: red, breathing. Web Animations rather than a CSS
/// keyframe, which a frame cannot declare; in the app it would be Tailwind's
/// `animate-pulse` or a keyframe in App.css.
function RecDot() {
  const dot = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const a = dot.current?.animate([{ opacity: 1 }, { opacity: 0.3 }, { opacity: 1 }], {
      duration: 1400,
      iterations: Infinity,
      easing: "ease-in-out",
    });
    return () => a?.cancel();
  }, []);
  return <span ref={dot} className="size-2 rounded-full bg-destructive" aria-hidden />;
}

function State({ label, note, children }: { label: string; note?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-baseline gap-2 px-1">
        <span className="text-ui font-medium text-foreground">{label}</span>
        {note && <span className="text-ui text-muted-foreground">{note}</span>}
      </div>
      {children}
    </div>
  );
}

const CARD =
  "relative rounded-2xl border border-edge-surface bg-composer shadow-[var(--shadow-composer,var(--shadow-surface))]";

/// A bot's chat, as today: the agent, model and effort picker on the left,
/// no stance or context ring, and the bot's task counts on the right.
function Toolbar({ bot }: { bot?: boolean }) {
  if (bot)
    return (
      <div className="flex min-w-0 items-center gap-0.5 px-1 pt-1.5">
        <Button variant="ghost" size="sm" className="gap-1 px-1.5 text-ui text-muted-foreground">
          <AgentIcon harness="claude_code" brand className="size-3.5" />
          <span>Opus 4.7</span>
          <span className="text-muted-foreground/60">High</span>
        </Button>
        <div className="ml-auto">
          <TaskStatus counts={{ working: 2, ready: 1, checks: 1, other: 3 }} onOpen={() => {}} />
        </div>
      </div>
    );
  return (
    <div className="flex min-w-0 items-center gap-0.5 px-1 pt-1.5">
      <Button variant="ghost" size="sm" className="gap-1 px-1.5 text-ui text-muted-foreground">
        Opus 4.7 · High
        <ChevronDown className="size-3" />
      </Button>
      <Button variant="ghost" size="sm" className="px-1.5 text-ui text-muted-foreground">
        Auto
      </Button>
      <div className="ml-auto">
        <ContextMeter used={61_000} max={200_000} />
      </div>
    </div>
  );
}

function Composer({
  bot,
  confirmDiscard,
  text,
  attach,
  recording,
  busy,
  level,
  secs,
}: {
  bot?: boolean;
  /// After the first Esc while dictating.
  confirmDiscard?: boolean;
  text?: string;
  attach?: boolean;
  recording?: boolean;
  busy?: boolean;
  level: number;
  secs: number;
}) {
  const noop = () => {};
  const stacked = !!text?.includes("\n");
  return (
    <div>
      <div className={CARD}>
        {/* Mounted for the card's whole life, as on a tab, so `active` fades it
            out on stop rather than cutting it. */}
        <RecordingBeam active={!!recording} level={level} />
        {attach && (
          <div className="px-2.5 pt-2.5">
            <div className="flex h-14 max-w-56 items-center gap-2 rounded-lg border border-hairline-strong bg-card px-2.5">
              <FileText className="size-5 text-muted-foreground" />
              <span className="min-w-0 truncate text-ui">crash-report.log</span>
            </div>
          </div>
        )}
        {/* Past one line the controls wrap under the text, as ChatInput's
            `stacked` does today; the + goes with them, so the text gets the
            card's full width and the row under it reads + … mic, send. The
            app measures the wrap; here a newline stands in for it. */}
        <div className={cn("flex items-end gap-1 px-2.5 py-2.5", stacked && "flex-wrap")}>
          <Button variant="ghost" size="icon-sm" aria-label="Attach files" className="mb-[3px] text-muted-foreground">
            <Plus />
          </Button>
          <div
            className={cn(
              "min-w-0 flex-1 px-1 py-1.5 text-prompt",
              text ? "whitespace-pre-wrap" : "text-muted-foreground",
              stacked && "order-first basis-full",
            )}
          >
            {text ?? (bot ? "Follow-up. @bots. /skills. &tasks. #issues and PRs." : "Follow-up. @ files, / commands, # issues")}
          </div>
          <div className="mb-[3px] ml-auto flex shrink-0 items-center gap-1">
            {recording ? (
              <>
                {/* The beam carries the level now, so the bars go. What stays
                    is DictateControl's recording pair, unchanged. */}
                <span className="flex items-center gap-1.5 px-1 text-ui tabular-nums text-muted-foreground">
                  <RecDot />
                  {Math.floor(secs / 60)}:{String(secs % 60).padStart(2, "0")}
                </span>
                {/* The first Esc arms the discard rather than doing it: the X
                    grows into a red Discard naming the key, and a second Esc
                    (or a click on it) throws the words away. Recording carries
                    on meanwhile; it settles back to the X after 3s untouched. */}
                {confirmDiscard ? (
                  <Button variant="destructive" size="sm" aria-label="Discard recording" className="gap-1.5 rounded-full pr-[3px] pl-2.5 text-ui">
                    Discard
                    <Kbd className="rounded-full bg-destructive/15 px-1.5 text-destructive">Esc</Kbd>
                  </Button>
                ) : (
                  <Button variant="ghost" size="icon-sm" aria-label="Discard recording" className="rounded-full text-muted-foreground">
                    <X strokeWidth={2} />
                  </Button>
                )}
                <Button size="icon-sm" aria-label="Stop and transcribe" className="rounded-full">
                  <Check strokeWidth={2.5} />
                </Button>
              </>
            ) : (
              <DictateControl
                state="idle"
                startedAt={null}
                savedAudio={null}
                onStart={noop}
                onStop={noop}
                onCancel={noop}
                onRetry={noop}
                onReveal={noop}
                canAgain={false}
                onAgain={noop}
              />
            )}
            {!recording && (
              <SendButton stopping={busy && !text} disabled={!busy && !text} title={busy ? "Stop" : "Send"} />
            )}
          </div>
        </div>
      </div>
      <Toolbar bot={bot} />
    </div>
  );
}

export default function Picked() {
  const { level, secs } = useFakeRecording();
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">Picked · today + attach in + beam</h1>
            <p className="text-ui text-muted-foreground">
              Today's composer with three changes: + moves inside the card on the left, the browser tab's beam
              sits on the card's bottom edge while dictating and brightens with the voice, and a red dot and timer stand in for the bars.
            </p>
          </header>
          <State label="Empty">
            <Composer level={level} secs={secs} />
          </State>
          <State label="Typed, with a file">
            <Composer level={level} secs={secs} attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Several lines" note="controls wrap under the text, + with them">
            <Composer
              level={level}
              secs={secs}
              text={`The server drops the socket after the Mac wakes from sleep, and the app only notices on the next send.

1. Find where the reconnect loop decides the socket is gone.
2. Make it check on wake instead of waiting for a send to fail.
3. Keep the backoff as it is, so a server that is really down is not hammered.

Log from last night attached.`}
            />
          </State>
          <State label="Dictating" note="red dot, timer, discard, stop; the beam carries the level">
            <Composer level={level} secs={secs} recording />
          </State>
          <State label="Dictating, after one Esc" note="Esc arms the discard; a second Esc throws the words away">
            <Composer level={level} secs={secs} recording confirmDiscard />
          </State>
          <State label="Bot chat" note="agent, model and effort on the left as today; task counts on the right">
            <Composer level={level} secs={secs} bot />
          </State>
          <State label="Turn running">
            <Composer level={level} secs={secs} busy />
          </State>
        </div>
      </main>
    </TooltipProvider>
  );
}
