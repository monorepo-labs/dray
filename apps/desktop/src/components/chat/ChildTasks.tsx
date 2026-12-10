import { useState } from "react";

import BotAvatar from "@/components/BotAvatar";
import { ChildTaskIcon } from "@/components/LineageIcons";
import Orb from "@/components/Orb";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import { seededAvatar } from "@/lib/botAvatar";
import type { CrewRow } from "@/lib/crew";
import { isModClick } from "@/lib/platform";
import { cn } from "@/lib/utils";

/// Above a task's composer while it has unsettled children: the child mark,
/// then one face per child, the working orb on any mid-turn. A task idle on
/// its own child reads as waiting rather than stuck, and a click opens the
/// child. Faces only; each one's title is on hover.
export default function ChildTasks({
  rows,
  onOpen,
}: {
  /// The task's direct children.
  rows: readonly CrewRow[];
  /// `alone`: a ⌘-click.
  onOpen: (sessionId: string, alone: boolean) => void;
}) {
  if (rows.length === 0) return null;
  const working = rows.some((r) => r.busy);
  return (
    <div className="mx-auto mb-2 w-full max-w-3xl px-3">
      <div className="flex items-center gap-1 rounded-xl border border-border/60 p-1">
        <span className={cn("flex size-7 items-center justify-center", working ? "text-foreground" : "text-muted-foreground")}>
          <ChildTaskIcon working={working} />
        </span>
        {rows.map((row) => (
          <Face key={row.item.sessionId} row={row} onOpen={onOpen} />
        ))}
      </div>
    </div>
  );
}

function Face({ row, onOpen }: { row: CrewRow; onOpen: (sessionId: string, alone: boolean) => void }) {
  const [hovered, setHovered] = useState(false);
  const id = row.item.sessionId;
  const prefetch = useHoverPrefetch(id);
  return (
    <button
      type="button"
      aria-label={row.item.title}
      title={row.item.title}
      onClick={(e) => onOpen(id, isModClick(e))}
      onPointerEnter={(e) => {
        setHovered(true);
        prefetch.onPointerEnter(e);
      }}
      onPointerLeave={() => {
        setHovered(false);
        prefetch.onPointerLeave();
      }}
      onPointerDown={prefetch.onPointerDown}
      className="flex size-7 cursor-pointer items-center justify-center rounded-md outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring"
    >
      {/* The Tasks tab's face, so a child looks the same in both places. */}
      {row.busy ? (
        <Orb state="working" label="Working" />
      ) : row.background ? (
        <Orb state="background" variant="spiral" label="Background tasks running" />
      ) : (
        <BotAvatar seed={id} avatar={seededAvatar(id)} follow={hovered} className="block size-5 scale-[1.18]" />
      )}
    </button>
  );
}
