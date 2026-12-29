import { Heart, Reply } from "lucide-react";

import { Button, buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { ReplyBox } from "../_feed/feed";
import type { Feed } from "../_feed2/feed";

const WIDE = "min-w-7 flex-1 gap-1.5 overflow-hidden px-0 transition-[flex-grow,background-color] duration-200 ease-out";
/// The composer's box at the small button's height, corners and text.
const BOX = cn(
  buttonVariants({ variant: null, size: "sm" }),
  "flex w-full cursor-auto justify-start border-edge-surface font-normal py-0 pr-px pl-2.5 [&_button]:size-6 [&_input]:h-6 [&_input]:text-[0.8rem]!",
);

/// Like and Reply, sharing the post's whole width. Reply opens the box in its
/// own place and Like folds to its heart, so nothing under them moves. An open
/// permission prompt has only the box, opened from beside its Deny, and a
/// question has no Reply at all: "Something else…" is where its reader types.
/// Both are bare until hovered.
export default function Actions({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const { liked, replying, draft } = feed.of(post.id);
  const question = !!(post.answers || post.questions);
  if (feed.open(post.id) && (question || !replying)) return null;
  return (
    <div data-actions="" className={cn("flex items-center gap-1.5", className)}>
      {!feed.open(post.id) && (
        <Button
          size="sm"
          variant="ghost"
          aria-label="Like"
          aria-pressed={liked}
          onClick={() => feed.like(post.id)}
          className={cn(WIDE, replying && "grow-0")}
        >
          <Heart key={String(liked)} className={cn("shrink-0 fill-current", liked ? "animate-in text-destructive duration-300 zoom-in-50" : "text-muted-foreground")} />
          {!replying && (liked ? "Liked" : "Like")}
        </Button>
      )}
      {replying ? (
        <div
          className="min-w-0 flex-1"
          // Pressing the mic or Send must not count as leaving the box.
          onMouseDown={(e) => !(e.target as HTMLElement).closest("input") && e.preventDefault()}
          // The window losing focus blurs it too, and keeps it the active element.
          onBlur={(e) => !draft.trim() && document.activeElement !== e.target && feed.reply(post.id)}
          onKeyDown={(e) => e.key === "Escape" && feed.reply(post.id)}
        >
          <ReplyBox post={post} feed={feed} className={BOX} />
        </div>
      ) : question ? null : (
        <Button size="sm" variant="ghost" onClick={() => feed.reply(post.id)} className={WIDE}>
          <Reply className="shrink-0 text-muted-foreground" />
          Reply
        </Button>
      )}
    </div>
  );
}
