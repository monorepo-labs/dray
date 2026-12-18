import { useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import { FolderIcon } from "@/components/DrayIcons";
import { Face, Headline, Keys, StepBody, useKeys, wrap } from "@/components/onboarding/BotSteps";
import Spinner from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { sessionsIn, totalOf, type useImportSessions } from "@/lib/importSessions";
import { agentLabel } from "@/lib/model";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar } from "@/types/events";

/// Onboarding's offer to bring in the reader's sessions from other agents
/// (#2294), shown only where some were found: each folder on a switch, all on,
/// with the total picked in the headline. `onDone` follows the import with how
/// many came in, or Not now with none.
export function ImportStep({
  avatar,
  imports,
  onDone,
}: {
  avatar: Avatar;
  imports: ReturnType<typeof useImportSessions>;
  onDone: (imported: number) => void;
}) {
  const { projects, picked, toggle, run, busy, error } = imports;
  const list = projects ?? [];
  const [at, setAt] = useState(0);
  const count = sessionsIn(list, picked);
  const go = async () => {
    if (busy) return;
    if (count === 0) return onDone(0);
    const imported = await run();
    if (imported !== null) onDone(imported);
  };
  useKeys({
    ArrowUp: () => list.length && setAt((n) => wrap(n - 1, list.length)),
    ArrowDown: () => list.length && setAt((n) => wrap(n + 1, list.length)),
    " ": () => list[at] && !busy && toggle(list[at].path),
    Enter: () => void go(),
    Escape: () => !busy && onDone(0),
  });

  return (
    <>
      <StepBody>
        <div className="flex h-10 w-[min(960px,calc(100%-48px))] items-center gap-4">
          <Face avatar={avatar} size={40} />
          <Headline lead="Import sessions" rest={totalOf(list, picked)} />
        </div>
        <div className="mt-12 flex max-h-[320px] w-[min(960px,calc(100%-48px))] flex-col overflow-y-auto">
          {list.map((p, i) => {
            const on = picked.has(p.path);
            return (
              <div
                key={p.path}
                onMouseEnter={() => setAt(i)}
                onClick={() => !busy && toggle(p.path)}
                className={cn("flex h-10 w-full shrink-0 cursor-pointer items-center gap-4 transition-opacity", i !== at && "opacity-55")}
              >
                <span className="flex w-12 shrink-0 justify-center text-white/40 [&>svg]:size-5">
                  <FolderIcon />
                </span>
                <span title={p.path} className={cn("min-w-0 flex-1 truncate text-[20px] leading-7", on ? "text-white" : "text-white/40")}>
                  {p.name}
                </span>
                <span className="flex shrink-0 items-center gap-4 text-[13px] leading-[18px] text-white/40">
                  {p.agents.map((a) => (
                    <span key={a.harness} className="flex items-center gap-1 tabular-nums" aria-label={agentLabel(a.harness)}>
                      <AgentIcon harness={a.harness} className="size-4" />
                      {a.count > 1 && a.count}
                    </span>
                  ))}
                </span>
                <Switch
                  tabIndex={-1}
                  aria-label={p.name}
                  checked={on}
                  disabled={busy}
                  onClick={(e) => e.stopPropagation()}
                  onCheckedChange={() => toggle(p.path)}
                />
              </div>
            );
          })}
        </div>
        {error && <p className="mt-4 text-[13px] leading-[18px] text-[#e84447]">{error}</p>}
      </StepBody>
      <Keys
        keys={[
          { caps: ["↑", "↓"], label: "Pick" },
          { caps: ["space"], label: "Switch" },
          busy
            ? { caps: ["↵"], label: "Importing" }
            : { caps: ["↵"], label: count ? "Import" : "Done", onClick: () => void go() },
          { caps: ["esc"], label: "Not now", bright: true, onClick: () => !busy && onDone(0) },
        ]}
      />
      {busy && (
        <span className="absolute inset-x-0 top-[548px] flex justify-center text-white/60">
          <Spinner className="size-4" />
        </span>
      )}
    </>
  );
}
