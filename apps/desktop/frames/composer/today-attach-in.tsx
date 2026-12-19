import { useEffect, useRef, type ReactNode } from "react";
import { Check, ChevronDown, FileText, Mic, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "sLLO0", title: "A · Attach in, rolling trace", width: 880, of: "frame:composer/today" };

/// A made-up voice: syllables riding a phrase envelope, deterministic so the
/// frame renders the same every time. Drawn twice and scrolled by CSS, so the
/// page never re-renders and a snap can settle.
const VOICE = Array.from({ length: 96 }, (_, i) => {
  const t = i * 0.07;
  const phrase = 0.15 + 0.85 * Math.max(0, Math.sin(t * 1.8 + 0.4)) ** 0.5;
  const syllable = 0.5 + 0.5 * Math.sin(t * 11 + Math.sin(t * 3) * 2);
  const grain = 0.6 + 0.4 * Math.abs(Math.sin(i * 12.9898) * 43758.5453 % 1);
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

/// Level history, newest on the right, scrolling left: what was just said
/// stays on screen a few seconds instead of being thrown away every 50ms. In
/// the app it is a ring buffer of the polled level; here it is CSS.
function Trace() {
  const strip = useLoop<HTMLDivElement>([{ transform: "translateX(0)" }, { transform: "translateX(-50%)" }], 7000);
  return (
    <div
      className="h-6 flex-1 overflow-hidden"
      style={{ maskImage: "linear-gradient(to right, transparent, black 40%)" }}
      aria-hidden
    >
      <div ref={strip} className="flex h-full w-max items-center gap-[3px]">
        {[...VOICE, ...VOICE].map((v, i) => (
          <div key={i} className="w-[2px] shrink-0 rounded-full bg-foreground" style={{ height: `${Math.max(8, v * 100)}%` }} />
        ))}
      </div>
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
    <div>
      <div className={CARD}>
        {attach && (
          <div className="px-3 pt-3 pl-12">
            <div className="flex h-14 max-w-56 items-center gap-2 rounded-lg border border-hairline-strong bg-card px-2.5">
              <FileText className="size-5 text-muted-foreground" />
              <span className="min-w-0 truncate text-ui">crash-report.log</span>
            </div>
          </div>
        )}
        <div className="flex items-end gap-1 px-2.5 py-2.5">
          {/* Mirrors the right edge: one 28px control each side of the text. */}
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Attach files"
            className="mb-[3px] text-muted-foreground"
          >
            <Plus />
          </Button>

          {recording ? (
            <div className="flex min-w-0 flex-1 items-center gap-3 px-1 py-1">
              <span className="text-ui tabular-nums text-muted-foreground">0:07</span>
              <Trace />
            </div>
          ) : (
            <div className={text ? "flex-1 px-1 py-1.5 text-prompt" : "flex-1 px-1 py-1.5 text-prompt text-muted-foreground"}>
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


export default function AttachIn() {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">A · Attach in, rolling trace</h1>
            <p className="text-ui text-muted-foreground">
              The smallest move. + leaves the toolbar for the card's left edge, so the card reads as one row
              with a control at each end. Dictation trades the placeholder for a timer and a trace that
              scrolls, so a pause still shows the sentence before it.
            </p>
          </header>
          <State label="Empty">
            <Composer />
          </State>
          <State label="Typed, with a file" note="the tray lines up with the text, not the +">
            <Composer attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Dictating" note="trace takes the text's place; discard and stop unchanged">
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
