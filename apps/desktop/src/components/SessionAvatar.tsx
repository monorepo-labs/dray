import BotFace from "@/components/BotFace";
import { cn } from "@/lib/utils";

/// A session's own mark, drawn from its id.
///
/// Deliberately not [Avatar] with a generated face behind it. That component
/// draws a **person** — a GitHub or Gravatar picture with their initial
/// standing in until it loads — and a generated shape there would read as a
/// face someone chose. A session is not an account and has never had a
/// picture, so it is the one place a generated mark says something true.
///
/// Seeded on the id, not on the title: the app writes titles itself and rewrites
/// them, and a mark that changes when a session is retitled is not a mark.
export default function SessionAvatar({ sessionId, className }: { sessionId: string; className?: string }) {
  // The figure alone, on no plate, still: a session's mark is not a bot.
  return <BotFace seed={sessionId} avatar={null} className={cn("size-4 shrink-0", className)} />;
}
