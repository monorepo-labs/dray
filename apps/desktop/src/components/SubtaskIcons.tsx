import { cn } from "@/lib/utils";

/// Six arms from the centre, the first pointing up, clockwise, `from` out from
/// it: the spinner leaves a hole in the middle.
function arms(from: number): string[] {
  return Array.from({ length: 6 }, (_, i) => {
    const a = ((-90 + i * 60) * Math.PI) / 180;
    const p = (r: number) => `${(8 + r * Math.cos(a)).toFixed(2)} ${(8 + r * Math.sin(a)).toFixed(2)}`;
    return `M${p(from)}L${p(6)}`;
  });
}
const SPOKES = arms(1.5);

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
