import { useEffect, useState, type ReactNode } from "react";
import { Check, ChevronDown, FileText, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import DictateControl from "@/components/composer/DictateControl";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "AKuiG", title: "Composer — today", width: 880 };

/// A made-up voice: syllables riding a slow phrase envelope.
function useFakeLevel() {
  const [level, setLevel] = useState(0);
  useEffect(() => {
    const id = setInterval(() => {
      const t = performance.now() / 1000;
      const phrase = Math.max(0, Math.sin(t * 0.9)) ** 0.6;
      const syllable = 0.5 + 0.5 * Math.sin(t * 11 + Math.sin(t * 3) * 2);
      setLevel(phrase * syllable * (0.55 + Math.random() * 0.45));
    }, 50);
    return () => clearInterval(id);
  }, []);
  return level;
}

/// The level bars as they shipped before the beam replaced them: nine,
/// tallest in the middle, drawn here since the app no longer has them.
function Bars({ level }: { level: number }) {
  const v = Math.min(1, level * 1.6);
  return (
    <div className="flex h-4 items-center gap-[2px] px-1 text-foreground" aria-hidden>
      {Array.from({ length: 9 }, (_, i) => {
        const shape = 1 - (Math.abs(i - 4) / 4) * 0.55;
        return (
          <span key={i} className="w-[2px] rounded-full bg-current" style={{ height: `${Math.max(0.18, v * shape) * 100}%` }} />
        );
      })}
    </div>
  );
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
      <div className="ml-auto">
        <ContextMeter used={61_000} max={200_000} />
      </div>
    </div>
  );
}

function Composer({
  text,
  attach,
  recording,
  busy,
  level,
}: {
  text?: string;
  attach?: boolean;
  recording?: boolean;
  busy?: boolean;
  level: number;
}) {
  const noop = () => {};
  return (
    <div>
      <div className={CARD}>
        {attach && (
          <div className="px-3 pt-3">
            <div className="flex h-14 max-w-56 items-center gap-2 rounded-lg border border-hairline-strong bg-card px-2.5">
              <FileText className="size-5 text-muted-foreground" />
              <span className="min-w-0 truncate text-ui">crash-report.log</span>
            </div>
          </div>
        )}
        <div className="flex items-end gap-1 px-3 py-3">
          <div className={text ? "flex-1 px-1 py-1 text-prompt" : "flex-1 px-1 py-1 text-prompt text-muted-foreground"}>
            {text ?? "Follow-up. @ files, / commands, # issues"}
          </div>
          <div className="ml-auto flex shrink-0 items-center gap-1">
            {recording ? (
              <div className="flex h-7 items-center gap-1">
                <Bars level={level} />
                <Button variant="ghost" size="icon-sm" aria-label="Discard recording" className="rounded-full text-muted-foreground">
                  <X strokeWidth={2} />
                </Button>
                <Button size="icon-sm" aria-label="Stop and transcribe" className="rounded-full">
                  <Check strokeWidth={2.5} />
                </Button>
              </div>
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
      <Toolbar />
    </div>
  );
}

export default function Today() {
  const level = useFakeLevel();
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">Today</h1>
            <p className="text-ui text-muted-foreground">
              The shipped composer, drawn with its real controls. Attach sits outside the card, first in the
              toolbar row.
            </p>
          </header>
          <State label="Empty">
            <Composer level={level} />
          </State>
          <State label="Typed, with a file">
            <Composer level={level} attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Dictating" note="nine bars between discard and stop">
            <Composer level={level} recording />
          </State>
          <State label="Turn running">
            <Composer level={level} busy />
          </State>
        </div>
      </main>
    </TooltipProvider>
  );
}
