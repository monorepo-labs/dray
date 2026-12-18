import { useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import { FolderIcon } from "@/components/DrayIcons";
import { Face, Headline, Keys, StepBody } from "@/components/onboarding/BotSteps";
import { Page } from "@/components/onboarding/Onboarding";
import { Switch } from "@/components/ui/switch";
import type { BotAvatar, Harness } from "@/types/events";

export const frame = { id: "6pzin", title: "Onboarding › Import · total under list", width: 1280, height: 800, of: "frame:session-import/today-onboarding" };

type Row = { path: string; name: string; agents: { harness: Harness; count: number }[] };
const IMPORTS: Row[] = [
  { path: "/Users/maya/code/pennant", name: "pennant", agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 6 }] },
  { path: "/Users/maya/code/ledger-api", name: "ledger-api", agents: [{ harness: "claude_code", count: 12 }, { harness: "pi", count: 3 }] },
  { path: "/Users/maya/code/invoice-pdf", name: "invoice-pdf", agents: [{ harness: "codex", count: 2 }] },
  { path: "/Users/maya/code/site", name: "site", agents: [{ harness: "claude_code", count: 8 }] },
  { path: "/Users/maya/code/dunning", name: "dunning", agents: [{ harness: "pi", count: 1 }, { harness: "codex", count: 4 }] },
];
const AVATAR = { shape: "round", hue: 250, colour: "white" } as BotAvatar;
const cn = (...c: (string | false | undefined)[]) => c.filter(Boolean).join(" ");
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/// Today's step (ImportStep): every folder on a switch, all on. One folder
/// icon for all: whether a folder is a project yet no longer shows.
function useStep() {
  const [picked, setPicked] = useState(() => new Set(IMPORTS.map((p) => p.path)));
  const [at, setAt] = useState(0);
  const toggle = (path: string) =>
    setPicked((was) => {
      const next = new Set(was);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const chosen = IMPORTS.filter((p) => picked.has(p.path));
  const sessions = chosen.reduce((n, p) => n + p.agents.reduce((m, a) => m + a.count, 0), 0);
  const total = `${plural(chosen.length, "project")} · ${plural(sessions, "session")}`;
  const rows = (
    <div className="mt-12 flex max-h-[320px] w-[min(960px,calc(100%-48px))] flex-col overflow-y-auto">
      {IMPORTS.map((p, i) => {
        const on = picked.has(p.path);
        return (
          <div
            key={p.path}
            onMouseEnter={() => setAt(i)}
            onClick={() => toggle(p.path)}
            className={cn("flex h-10 w-full shrink-0 cursor-pointer items-center gap-4 transition-opacity", i !== at && "opacity-55")}
          >
            <span className="flex w-12 shrink-0 justify-center text-white/40 [&>svg]:size-5">
              <FolderIcon />
            </span>
            <span className={cn("min-w-0 flex-1 truncate text-[20px] leading-7", on ? "text-white" : "text-white/40")}>{p.name}</span>
            <span className="flex shrink-0 items-center gap-4 text-[13px] leading-[18px] text-white/40">
              {p.agents.map((a) => (
                <span key={a.harness} className="flex items-center gap-1 tabular-nums">
                  <AgentIcon harness={a.harness} className="size-4" />
                  {a.count > 1 && a.count}
                </span>
              ))}
            </span>
            <Switch tabIndex={-1} aria-label={p.name} checked={on} onClick={(e) => e.stopPropagation()} onCheckedChange={() => toggle(p.path)} />
          </div>
        );
      })}
    </div>
  );
  const keys = (
    <Keys
      keys={[
        { caps: ["↑", "↓"], label: "Pick" },
        { caps: ["space"], label: "Switch" },
        { caps: ["↵"], label: sessions ? "Import" : "Done" },
        { caps: ["esc"], label: "Not now", bright: true },
      ]}
    />
  );
  return { rows, keys, total };
}

export default function OnboardingTotalBelow() {
  const { rows, keys, total } = useStep();
  return (
    <Page tiles>
      <main className="relative min-h-0 flex-1 overflow-hidden">
        <StepBody>
          <div className="flex h-10 w-[min(960px,calc(100%-48px))] items-center gap-4">
            <Face avatar={AVATAR} size={40} />
            <Headline lead="Import your existing sessions" rest="" />
          </div>
          {rows}
          <div className="mt-4 flex w-[min(960px,calc(100%-48px))] justify-end text-[13px] leading-[18px] text-white/40 tabular-nums">{total}</div>
        </StepBody>
        {keys}
      </main>
    </Page>
  );
}
