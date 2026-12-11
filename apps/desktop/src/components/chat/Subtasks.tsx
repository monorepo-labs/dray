import { useState } from "react";

import Orb from "@/components/Orb";
import { SubtaskIcon } from "@/components/SubtaskIcons";
import { Button } from "@/components/ui/button";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import type { CrewRow } from "@/lib/crew";
import { isModClick } from "@/lib/platform";

/// Rows drawn before "Show N more", as the Waiting on you card caps its own.
const ROWS_SHOWN = 5;

/// Above a task's composer while it has unsettled subtasks: the Waiting on you
/// card's shape, a row per subtask, so a task idle on its own subtask reads as
/// waiting rather than stuck. The orb holds the face's place while one works,
/// the subtask mark otherwise; a click opens it.
export default function Subtasks({
  rows,
  onOpen,
}: {
  /// The task's direct subtasks.
  rows: readonly CrewRow[];
  /// `alone`: a ⌘-click.
  onOpen: (sessionId: string, alone: boolean) => void;
}) {
  const [all, setAll] = useState(false);
  if (rows.length === 0) return null;
  const capped = !all && rows.length > ROWS_SHOWN;
  return (
    <div className="mx-auto mb-2 w-full max-w-3xl px-3">
      <div className="flex w-full flex-col rounded-xl border border-border/60 p-1">
        <div className="flex h-6 items-center pl-2 text-ui text-muted-foreground">
          <span>Subtasks</span>
          {rows.length > 1 && <span className="ml-1.5 text-muted-foreground/60 tabular-nums">{rows.length}</span>}
        </div>
        {(capped ? rows.slice(0, ROWS_SHOWN) : rows).map((row) => (
          <SubtaskRow key={row.item.sessionId} row={row} onOpen={onOpen} />
        ))}
        {rows.length > ROWS_SHOWN && (
          <Button variant="ghost" size="xs" className="w-full text-muted-foreground" onClick={() => setAll((a) => !a)}>
            {capped ? `Show ${rows.length - ROWS_SHOWN} more` : "Show less"}
          </Button>
        )}
      </div>
    </div>
  );
}

function SubtaskRow({ row, onOpen }: { row: CrewRow; onOpen: (sessionId: string, alone: boolean) => void }) {
  const id = row.item.sessionId;
  const prefetch = useHoverPrefetch(id);
  return (
    <button
      type="button"
      onClick={(e) => onOpen(id, isModClick(e))}
      onPointerEnter={prefetch.onPointerEnter}
      onPointerLeave={prefetch.onPointerLeave}
      onPointerDown={prefetch.onPointerDown}
      className="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-left outline-none hover:bg-[var(--fill-soft,color-mix(in_oklab,var(--muted)_50%,transparent))] focus-visible:ring-2 focus-visible:ring-ring"
    >
      <span className="flex size-6 shrink-0 items-center justify-center text-muted-foreground">
        {row.busy && !row.asking ? (
          <Orb state="working" size={24} label="Working" />
        ) : row.background ? (
          <Orb state="background" variant="spiral" size={24} label="Background tasks running" />
        ) : (
          <SubtaskIcon className="size-6" />
        )}
      </span>
      <span className="min-w-0 flex-1 truncate text-ui text-foreground">{row.item.title}</span>
    </button>
  );
}
