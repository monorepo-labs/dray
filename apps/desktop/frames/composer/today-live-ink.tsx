import { useEffect, useRef, type ReactNode } from "react";
import { Check, ChevronDown, FileText, Mic, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "AGpgl", title: "C · Live ink", width: 880, of: "frame:composer/today" };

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

function Toolbar({ dim }: { dim?: boolean }) {
  return (
    <div className={dim ? "flex min-w-0 items-center gap-0.5 px-1 pt-1.5 opacity-40" : "flex min-w-0 items-center gap-0.5 px-1 pt-1.5"}>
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

/// The words a streaming model has heard so far, written straight into the
/// draft in the muted ink and inked in for real once the stop lands. A batch
/// model has nothing to show until then and keeps the "Listening…" line.
function LiveWords() {
  const reveal = useLoop<HTMLSpanElement>(
    [
      // Starts mid-sentence, so a still frame shows words arriving.
      { maxWidth: "11em", offset: 0 },
      { maxWidth: "22em", offset: 0.35 },
      { maxWidth: "22em", offset: 0.6 },
      { maxWidth: "0em", offset: 0.6 },
      { maxWidth: "11em", offset: 1 },
    ],
    6000,
    "steps(10, end)",
  );
  const caret = useLoop<HTMLSpanElement>([{ opacity: 1 }, { opacity: 0 }, { opacity: 1 }], 1000, "steps(2, jump-none)");
  return (
    <span className="inline-flex items-baseline">
      <span className="text-foreground">Also check the reconnect loop</span>
      <span ref={reveal} className="inline-block overflow-hidden whitespace-nowrap align-bottom text-muted-foreground">
        &nbsp;and whether it backs off after the second failure
      </span>
      <span ref={caret} className="ml-px inline-block h-[1.1em] w-[2px] translate-y-[0.15em] rounded-full bg-foreground" />
    </span>
  );
}

/// A ring that breathes with the voice around the one control that ends it,
/// so the level and the way out are the same place on screen.
function Halo() {
  const ring = useLoop<HTMLSpanElement>(
    [
      { transform: "scale(1.35)", opacity: 0.28 },
      { transform: "scale(1)", opacity: 0.18 },
      { transform: "scale(1.45)", opacity: 0.3 },
      { transform: "scale(1.15)", opacity: 0.22 },
      { transform: "scale(1.6)", opacity: 0.32 },
      { transform: "scale(1.05)", opacity: 0.18 },
      { transform: "scale(1.35)", opacity: 0.28 },
    ],
    1700,
    "ease-in-out",
  );
  return <span ref={ring} className="pointer-events-none absolute inset-0 rounded-full bg-foreground" />;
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
          <div className="flex items-end gap-2 px-2.5 pt-2.5">
            <div className="flex h-14 max-w-56 items-center gap-2 rounded-lg border border-hairline-strong bg-card px-2.5">
              <FileText className="size-5 text-muted-foreground" />
              <span className="min-w-0 truncate text-ui">crash-report.log</span>
            </div>
          </div>
        )}
        <div className="flex items-end gap-1 px-2.5 py-2.5">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Attach files"
            className="mb-[3px] text-muted-foreground"
          >
            <Plus />
          </Button>

          <div
            className={
              text || recording
                ? "min-w-0 flex-1 px-1 py-1.5 text-prompt"
                : "min-w-0 flex-1 px-1 py-1.5 text-prompt text-muted-foreground"
            }
          >
            {recording ? <LiveWords /> : (text ?? "Follow-up. @ files, / commands, # issues")}
          </div>

          <div className="mb-[3px] ml-auto flex shrink-0 items-center gap-1.5">
            {recording ? (
              <>
                <Button variant="ghost" size="icon-sm" aria-label="Discard" className="rounded-full text-muted-foreground">
                  <X strokeWidth={2} />
                </Button>
                <span className="relative inline-flex">
                  <Halo />
                  <Button size="icon-sm" aria-label="Stop and transcribe" className="relative rounded-full">
                    <Check strokeWidth={2.5} />
                  </Button>
                </span>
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
      <Toolbar dim={recording} />
    </div>
  );
}

export default function LiveInk() {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">C · Live ink</h1>
            <p className="text-ui text-muted-foreground">
              No waveform at all. The streaming models already decode while you talk, so the words themselves
              are the meter: they land in the draft in muted ink and darken on stop. The level lives in a
              halo around Stop. + sits in the card, left of the text.
            </p>
          </header>
          <State label="Empty">
            <Composer />
          </State>
          <State label="Typed, with a file" note="the tray runs from the card's edge, over the +">
            <Composer attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Dictating" note="heard words in muted ink, caret where they land; toolbar steps back">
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
