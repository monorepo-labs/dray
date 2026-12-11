import { cn } from "@/lib/utils";

/// An open question's face in the "Waiting on you" card: the bot avatars'
/// triangle with a question mark in it, since a question has no asker to
/// draw. The silhouette is Blobatar's own triangle, so it sits in an avatar's
/// slot at an avatar's weight.
export default function QuestionGlyph({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 100 100" aria-hidden className={cn("block", className)}>
      <path
        transform="translate(0 8)"
        d="M43.53 22.74Q49.7 12.53 55.69 22.84L76.05 57.89Q82.04 68.2 69.88 68.1L28.56 67.76Q16.4 67.66 22.57 57.45L43.53 22.74Z"
        className="fill-foreground/80"
      />
      <g
        transform="translate(30.3 36.8) scale(1.6)"
        fill="none"
        strokeWidth={2.75}
        strokeLinecap="round"
        strokeLinejoin="round"
        className="stroke-background"
      >
        <path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" />
        <path d="M12 17h.01" />
      </g>
    </svg>
  );
}
