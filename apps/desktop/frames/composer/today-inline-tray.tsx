import { useEffect, useRef, type ReactNode } from "react";
import { Check, ChevronDown, FileText, ImageIcon, Mic, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "oqS32", title: "E · Inline chips, centre-out voice", width: 880, of: "frame:composer/today" };

/// A made-up voice, deterministic so the frame renders the same every time.
const VOICE = Array.from({ length: 60 }, (_, i) => {
  const t = i * 0.07;
  const phrase = 0.2 + 0.8 * Math.max(0, Math.sin(t * 2.2 + 0.4)) ** 0.5;
  const syllable = 0.5 + 0.5 * Math.sin(t * 11 + Math.sin(t * 3) * 2);
  const grain = 0.6 + 0.4 * Math.abs((Math.sin(i * 12.9898) * 43758.5453) % 1);
  return phrase * syllable * grain;
});

/// Endless motion without re-rendering: the Web Animations API, so the DOM
/// never changes and Mirror's snap can settle.
function useLoop<T extends HTMLElement>(frames: Keyframe[], ms: number) {
  const ref = useRef<T>(null);
  useEffect(() => {
    const a = ref.current?.animate(frames, { duration: ms, iterations: Infinity, easing: "linear" });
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

function Toolbar() {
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

/// One half of the voice: newest at the card's middle, drifting outward.
function Half({ flip }: { flip?: boolean }) {
  const strip = useLoop<HTMLDivElement>([{ transform: "translateX(-50%)" }, { transform: "translateX(0)" }], 6000);
  return (
    <div
      className="h-7 min-w-0 flex-1 overflow-hidden"
      style={{
        transform: flip ? "scaleX(-1)" : undefined,
        maskImage: "linear-gradient(to right, black, black 30%, transparent)",
      }}
      aria-hidden
    >
      <div ref={strip} className="flex h-full w-max flex-row-reverse items-center gap-[3px]">
        {[...VOICE, ...VOICE].map((v, i) => (
          <div key={i} className="w-[2px] shrink-0 rounded-full bg-foreground" style={{ height: `${Math.max(8, v * 100)}%` }} />
        ))}
      </div>
    </div>
  );
}

/// What was attached, as chips inside the text's own flow, the way a token
/// field holds them: the words carry on after them and the card grows a band
/// only when the line runs out.
function Chips() {
  return (
    <>
      <span className="mr-1 inline-flex h-7 items-center gap-1.5 rounded-md border border-hairline-strong bg-card pr-1 pl-2 align-middle text-ui">
        <FileText className="size-3.5 text-muted-foreground" />
        crash-report.log
        <X className="size-3 text-muted-foreground" />
      </span>
      <span className="mr-1.5 inline-flex h-7 items-center gap-1.5 rounded-md border border-hairline-strong bg-card pr-1 pl-2 align-middle text-ui">
        <ImageIcon className="size-3.5 text-muted-foreground" />
        sleep.png
        <X className="size-3 text-muted-foreground" />
      </span>
    </>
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
    <div>
      <div className={CARD}>
        <div className="flex items-end gap-1 px-2.5 py-2.5">
          <Button variant="ghost" size="icon-sm" aria-label="Attach files" className="mb-[3px] text-muted-foreground">
            <Plus />
          </Button>

          {recording ? (
            <div className="flex min-w-0 flex-1 items-center gap-1 px-1 py-1">
              <Half flip />
              <span className="shrink-0 px-2 text-ui tabular-nums text-muted-foreground">0:07</span>
              <Half />
            </div>
          ) : (
            <div
              className={
                text
                  ? "min-w-0 flex-1 px-1 py-1.5 text-prompt leading-8"
                  : "min-w-0 flex-1 px-1 py-1.5 text-prompt text-muted-foreground"
              }
            >
              {attach && <Chips />}
              {text ?? "Follow-up. @ files, / commands, # issues"}
            </div>
          )}

          <div className="mb-[3px] ml-auto flex shrink-0 items-center gap-1">
            {recording ? (
              <>
                <Button variant="ghost" size="icon-sm" aria-label="Discard" className="rounded-full text-muted-foreground">
                  <X strokeWidth={2} />
                </Button>
                <Button size="icon-sm" aria-label="Stop and transcribe" className="rounded-full">
                  <Check strokeWidth={2.5} />
                </Button>
              </>
            ) : (
              <>
                <Button variant="ghost" size="icon-sm" aria-label="Dictate" className="rounded-full text-muted-foreground">
                  <Mic />
                </Button>
                <SendButton stopping={busy && !text} disabled={!busy && !text} title={busy ? "Stop" : "Send"} />
              </>
            )}
          </div>
        </div>
      </div>
      <Toolbar />
    </div>
  );
}

export default function InlineTray() {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">E · Inline chips, centre-out voice</h1>
            <p className="text-ui text-muted-foreground">
              + and what it attached live together at the card's left. Files are chips in the text itself, not a
              tray of tiles, so attaching never adds a band above the text. Dictation draws from the middle out:
              the timer is the source, the voice spreads both ways and fades at the edges.
            </p>
          </header>
          <State label="Empty">
            <Composer />
          </State>
          <State label="Typed, with files" note="chips sit in the text like tokens; the line wraps round them">
            <Composer attach text="Why does the server drop the socket after a sleep? Log and screenshot attached." />
          </State>
          <State label="Dictating" note="newest sound at the timer, moving outward">
            <Composer recording />
          </State>
          <State label="Turn running">
            <Composer busy />
          </State>
        </div>
      </main>
    </TooltipProvider>
  );
}
