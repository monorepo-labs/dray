import { cn } from "@/lib/utils";

/// The two lineage marks share the sidebar's tree rail: a 1px elbow from a dot
/// at the top left down and over to a dot at the bottom right. The solid dot
/// says which end the mark points at; the ring is the row it sits on.
/// Drawn at 16px only: the rail sits on half pixels so it stays crisp.
function Rail({ toChild, dim = false }: { toChild: boolean; dim?: boolean }) {
  return (
    <svg viewBox="0 0 16 16" className="absolute inset-0 size-full" fill="none" stroke="currentColor" strokeWidth="1">
      {toChild ? (
        <>
          <circle cx="4.5" cy="4.5" r="1.5" />
          {/* Dimmed while the spark runs it, or a bead of the line's own
              colour on the line reads as nothing at this size. */}
          <path d="M4.5 6.5V11.5H8.5" className={dim ? "motion-safe:opacity-35" : undefined} />
          <circle cx="11.5" cy="11.5" r="3" fill="currentColor" stroke="none" />
        </>
      ) : (
        <>
          <circle cx="4.5" cy="4.5" r="3" fill="currentColor" stroke="none" />
          <path d="M4.5 7.5V11.5H9.5" />
          <circle cx="11.5" cy="11.5" r="1.5" />
        </>
      )}
    </svg>
  );
}

/// On a task that has children of its own: the child end solid. `working`
/// sends a spark down the rail while a child takes a turn, and the child end
/// rings as it lands, so a parent sitting idle on its child never reads as
/// stuck.
export function ChildTaskIcon({ working = false, className }: { working?: boolean; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn(
        "relative block size-4 shrink-0",
        // Its own layer, as the orb takes: a looping animation in a row would
        // otherwise repaint the row's whole layer (DRA-159).
        working && "will-change-transform [contain:strict]",
        className,
      )}
    >
      <Rail toChild dim={working} />
      {working && (
        <>
          <span className="absolute top-[5.5px] left-[3.5px] size-0.5 rounded-full bg-current opacity-0 motion-safe:animate-lineage-spark" />
          <span className="absolute top-[8.5px] left-[8.5px] size-1.5 rounded-full border border-current opacity-0 motion-safe:animate-lineage-ping" />
        </>
      )}
    </span>
  );
}

/// On a task some other task started: the parent end solid.
export function ParentTaskIcon({ className }: { className?: string }) {
  return (
    <span aria-hidden className={cn("relative block size-4 shrink-0", className)}>
      <Rail toChild={false} />
    </span>
  );
}

/// A row's child badge: the mark, and the count where there is more than one.
export function ChildBadge({
  count,
  working,
  className,
}: {
  count: number;
  working: boolean;
  className?: string;
}) {
  if (count === 0) return null;
  const label = working ? "Child task working" : count > 1 ? `${count} child tasks` : "Child task";
  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      className={cn(
        "flex shrink-0 items-center gap-0.5 text-[12px] tabular-nums",
        working ? "text-foreground" : "text-muted-foreground",
        className,
      )}
    >
      <ChildTaskIcon working={working} />
      {count > 1 && <span>{count}</span>}
    </span>
  );
}
