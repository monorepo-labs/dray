import BotAvatar from "@/components/BotAvatar";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { seededAvatar } from "@/lib/botAvatar";
import { isModClick } from "@/lib/platform";
import { cn } from "@/lib/utils";

/// Six arms from the centre, the first pointing up, clockwise. `from` leaves a
/// hole in the middle, which the spinner wants and the plain mark does not.
function arms(from: number): string[] {
  return Array.from({ length: 6 }, (_, i) => {
    const a = ((-90 + i * 60) * Math.PI) / 180;
    const p = (r: number) => `${(8 + r * Math.cos(a)).toFixed(2)} ${(8 + r * Math.sin(a)).toFixed(2)}`;
    return `M${p(from)}L${p(6)}`;
  });
}
const MARK = arms(0).join("");
const SPOKES = arms(1.5);

/// The subtask mark: a task some other task started.
export function SubtaskIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 16 16"
      aria-hidden
      className={cn("block size-4 shrink-0", className)}
      fill="none"
      stroke="currentColor"
      strokeWidth="1.25"
      strokeLinecap="round"
    >
      <path d={MARK} />
    </svg>
  );
}

/// On a task while any of its subtasks work: the mark as a spinner, one bright
/// arm with the rest fading behind it, turned a sixth at a time. Nothing while
/// they sit idle; the Subtasks card says that.
export function SubtaskSpinner({ className }: { className?: string }) {
  return (
    <span
      role="img"
      aria-label="Subtasks working"
      title="Subtasks working"
      // Its own layer, as the orb takes: a looping animation in a row would
      // otherwise repaint the row's whole layer (DRA-159).
      className={cn("block size-4 shrink-0 text-foreground will-change-transform [contain:strict]", className)}
    >
      <svg
        viewBox="0 0 16 16"
        className="size-full motion-safe:animate-subtask-spin"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.25"
        strokeLinecap="round"
      >
        {SPOKES.map((d, i) => (
          // The arm before the lit one trails brightest, so the turn reads clockwise.
          <path key={d} d={d} strokeOpacity={Math.max(0.2, 1 - ((6 - i) % 6) / 6)} />
        ))}
      </svg>
    </span>
  );
}

/// A subtask's mark as a way up: the tooltip names the task that started it,
/// and a click opens that task.
export function SubtaskMark({
  parentId,
  parentTitle,
  onOpen,
  className,
}: {
  parentId: string;
  parentTitle: string;
  /// `alone`: a ⌘-click.
  onOpen: (sessionId: string, alone: boolean) => void;
  className?: string;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={`Subtask of ${parentTitle}`}
          className={cn(
            "flex shrink-0 cursor-pointer items-center justify-center rounded text-muted-foreground hover:text-foreground",
            className,
          )}
          onClick={(e) => {
            e.stopPropagation();
            onOpen(parentId, isModClick(e));
          }}
        >
          <SubtaskIcon />
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom">
        <BotAvatar seed={parentId} avatar={seededAvatar(parentId)} className="block size-4 shrink-0" />
        {parentTitle}
      </TooltipContent>
    </Tooltip>
  );
}
