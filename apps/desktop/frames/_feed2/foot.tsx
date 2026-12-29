import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { LikeIcon, ReplyBox } from "../_feed/feed";
import type { Feed } from "./feed";

/// Like beside a reply box that is always there. An open prompt has no Like, so
/// the box takes the whole row. `small` is its size inside a timeline post.
export default function Foot({ post, feed, small, className }: { post: Post; feed: Feed; small?: boolean; className?: string }) {
  const { liked } = feed.of(post.id);
  return (
    <div data-actions="" className={cn("flex items-center gap-2", className)}>
      {!feed.open(post.id) && (
        <Button
          variant="outline"
          size="icon"
          aria-label="Like"
          aria-pressed={liked}
          onClick={() => feed.like(post.id)}
          className={small ? "size-9.5 rounded-xl [&_svg]:size-[18px]" : "size-11 rounded-2xl [&_svg]:size-5"}
        >
          <LikeIcon on={liked} />
        </Button>
      )}
      <ReplyBox post={post} feed={feed} always className={cn("min-w-0 flex-1", small && "rounded-xl p-1 pl-3.5")} />
    </div>
  );
}
