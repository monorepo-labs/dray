import { useEffect, useRef, type ReactNode } from "react";
import { Check, ChevronDown, FileText, Mic, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "VeZCL", title: "B · One deck", width: 880, of: "frame:composer/today" };

/// A made-up voice, deterministic so the frame renders the same every time.
const VOICE = Array.from({ length: 120 }, (_, i) => {
  const t = i * 0.07;
  const phrase = 0.15 + 0.85 * Math.max(0, Math.sin(t * 1.8 + 0.4)) ** 0.5;
  const syllable = 0.5 + 0.5 * Math.sin(t * 11 + Math.sin(t * 3) * 2);
  const grain = 0.6 + 0.4 * Math.abs((Math.sin(i * 12.9898) * 43758.5453) % 1);
  return phrase * syllable * grain;
});

/// Endless motion without re-rendering: the Web Animations API, so the DOM
/// never changes and Mirror's snap can settle.
function useLoop<T extends HTMLElement>(frames: Keyframe[], ms: number, easing = "linear") {
  const ref = useRef<T>(null);
  useEffect(() => {
    const a = ref.current?.animate(frames, { duration: ms, iterations: Infinity, easing });
    return () => a?.cancel();
  }, []);
  return ref;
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

/// Mirrored about the middle line, so it reads as sound rather than as a bar chart.
function Trace() {
  const strip = useLoop<HTMLDivElement>([{ transform: "translateX(0)" }, { transform: "translateX(-50%)" }], 9000);
  return (
    <div
      className="h-5 min-w-0 flex-1 overflow-hidden"
      style={{ maskImage: "linear-gradient(to right, transparent, black 25%, black 92%, transparent)" }}
      aria-hidden
    >
      <div ref={strip} className="flex h-full w-max items-center gap-[3px]">
        {[...VOICE, ...VOICE].map((v, i) => (
          <div key={i} className="w-[2px] shrink-0 rounded-full bg-foreground/80" style={{ height: `${Math.max(10, v * 100)}%` }} />
        ))}
      </div>
    </div>
  );
}

function Pulse() {
  const dot = useLoop<HTMLSpanElement>(
    [{ opacity: 1, transform: "scale(1)" }, { opacity: 0.35, transform: "scale(0.7)" }, { opacity: 1, transform: "scale(1)" }],
    1400,
    "ease-in-out",
  );
  return <span ref={dot} className="size-1.5 rounded-full bg-foreground" />;
}

function Deck({ busy, text }: { busy?: boolean; text?: string }) {
  return (
    <div className="flex items-center gap-0.5 px-2 pb-2">
      <Button variant="ghost" size="icon-sm" aria-label="Attach files" className="text-muted-foreground">
        <Plus />
      </Button>
      <Button variant="ghost" size="sm" className="gap-1 px-1.5 text-ui text-muted-foreground">
        Opus 4.7 · High
        <ChevronDown className="size-3" />
      </Button>
      <Button variant="ghost" size="sm" className="px-1.5 text-ui text-muted-foreground">
        Auto
      </Button>
      <div className="ml-auto flex items-center gap-1">
        <ContextMeter used={61_000} max={200_000} />
        <Button variant="ghost" size="icon-sm" aria-label="Dictate" className="rounded-full text-muted-foreground">
          <Mic />
        </Button>
        <SendButton stopping={busy && !text} disabled={!busy && !text} title={busy ? "Stop" : "Send"} />
      </div>
    </div>
  );
}

/// The deck turns into the recorder in place: same height, same edges, so
/// nothing above it moves and the text already typed stays where it was.
function RecorderDeck() {
  return (
    <div className="flex items-center gap-2 px-2 pb-2">
      <Button variant="ghost" size="icon-sm" aria-label="Discard recording" className="rounded-full text-muted-foreground">
        <X strokeWidth={2} />
      </Button>
      <div className="flex h-7 min-w-0 flex-1 items-center gap-2.5 rounded-full bg-veil-raised px-3">
        <Pulse />
        <span className="text-ui tabular-nums text-muted-foreground">0:07</span>
        <Trace />
        <Kbd>esc</Kbd>
      </div>
      <Button size="icon-sm" aria-label="Stop and transcribe" className="rounded-full">
        <Check strokeWidth={2.5} />
      </Button>
    </div>
  );
}

function Composer({
  text,
  attach,
  recording,
  busy,
}: {
  text?: string;
  attach?: boolean;
  recording?: boolean;
  busy?: boolean;
}) {
  return (
    <div className={CARD}>
      {attach && (
        <div className="px-3 pt-3">
          <div className="flex h-14 max-w-56 items-center gap-2 rounded-lg border border-hairline-strong bg-card px-2.5">
            <FileText className="size-5 text-muted-foreground" />
            <span className="min-w-0 truncate text-ui">crash-report.log</span>
          </div>
        </div>
      )}
      <div
        className={
          text
            ? "min-h-14 px-4 pt-3.5 pb-2 text-prompt"
            : "min-h-14 px-4 pt-3.5 pb-2 text-prompt text-muted-foreground"
        }
      >
        {text ?? "Follow-up. @ files, / commands, # issues"}
      </div>
      {recording ? <RecorderDeck /> : <Deck busy={busy} text={text} />}
    </div>
  );
}

export default function OneDeck() {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">B · One deck</h1>
            <p className="text-ui text-muted-foreground">
              Everything moves into the card. Text on top, one deck under it: attach, model and stance on the
              left, context, mic and send on the right. The row under the card goes away, so the composer is
              one object with one edge.
            </p>
          </header>
          <State label="Empty">
            <Composer />
          </State>
          <State label="Typed, with a file">
            <Composer attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Dictating" note="the deck becomes the recorder; typed text stays put">
            <Composer recording text="Also check the reconnect loop —" />
          </State>
          <State label="Turn running">
            <Composer busy />
          </State>
        </div>
      </main>
    </TooltipProvider>
  );
}
