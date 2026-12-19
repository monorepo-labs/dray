import { useEffect, useState, type ReactNode } from "react";
import { BorderBeam } from "border-beam";
import { Check, ChevronDown, FileText, Mic, Plus, X } from "lucide-react";

import ContextMeter from "@/components/composer/ContextMeter";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";

export const frame = { id: "dToD0", title: "D · Border beam", width: 880, of: "frame:composer/today" };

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

/// AgentBeam's beam, as the browser tab draws it while an agent drives it:
/// same package, same `line` preset, same bottom-edge mask and back-and-forth
/// travel. Only the radius (the card's 16px) and the corner inset differ.
/// Built for real, AgentBeam would take `active` instead of reading
/// `useDriven(tab)`, and the recorder's level could ride `strength`.
function RecordingBeam({ active }: { active: boolean }) {
  const resolvedMode = useMode();
  return (
    <BorderBeam
      size="line"
      theme={resolvedMode}
      active={active}
      borderRadius={16}
      aria-hidden
      style={{
        position: "absolute",
        inset: 0,
        pointerEvents: "none",
        maskImage:
          "linear-gradient(to top, #000 30%, transparent 70%), linear-gradient(to right, transparent 14px, #000 22px, #000 calc(100% - 22px), transparent calc(100% - 14px))",
        maskComposite: "intersect",
        WebkitMaskComposite: "source-in",
        animationDirection: "alternate",
      }}
    >
      <span />
    </BorderBeam>
  );
}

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
        {/* Mounted for the card's whole life, as on a tab, so `active` fades it
            out on stop rather than cutting it. */}
        <RecordingBeam active={!!recording} />
        {attach && (
          <div className="px-2.5 pt-2.5">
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
              text && !recording
                ? "min-w-0 flex-1 px-1 py-1.5 text-prompt"
                : "min-w-0 flex-1 px-1 py-1.5 text-prompt text-muted-foreground"
            }
          >
            {recording ? "Listening…" : (text ?? "Follow-up. @ files, / commands, # issues")}
          </div>

          <div className="mb-[3px] ml-auto flex shrink-0 items-center gap-1">
            {recording ? (
              <>
                <span className="px-1.5 text-ui tabular-nums text-muted-foreground">0:07</span>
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

export default function Beam() {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background p-10 text-foreground">
        <div className="mx-auto flex max-w-3xl flex-col gap-10">
          <header className="flex flex-col gap-1 px-1">
            <h1 className="text-lg font-semibold">D · Border beam</h1>
            <p className="text-ui text-muted-foreground">
              Recording is the whole box, not a widget in it. The browser tab's AgentBeam runs along the card's
              bottom edge while the mic is open, the same light that already means "something is live here".
              No bars: a timer, discard and stop. + sits in the card, left of the text.
            </p>
          </header>
          <State label="Empty">
            <Composer />
          </State>
          <State label="Typed, with a file">
            <Composer attach text="Why does the server drop the socket after a sleep? Log attached." />
          </State>
          <State label="Dictating" note="beam on the bottom edge, back and forth, fades out on stop">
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
