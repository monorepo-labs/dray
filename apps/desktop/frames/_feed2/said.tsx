import Avatar from "@/components/Avatar";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import type { Feed } from "./feed";
import { ME } from "./me";

/// The reader's side of a post, "You: …" on the post's own edge. Messages they
/// sent first, then what they picked. `avatar` puts their
/// picture where "You:" is.
export default function Said({ post, feed, avatar, className }: { post: Post; feed: Feed; avatar?: boolean; className?: string }) {
  const { said, answer } = feed.of(post.id);
  const lines = answer ? [...said, answer] : said;
  if (!lines.length) return null;
  if (!avatar)
    return (
      <div className={cn("flex flex-col gap-1", className)}>
        {lines.map((text, i) => (
          <p key={i} className="text-base leading-normal wrap-anywhere whitespace-pre-wrap">
            <span className="text-muted-foreground">You:</span> {text}
          </p>
        ))}
      </div>
    );
  return (
    <div className={cn("flex items-start gap-2.5", className)}>
      <Avatar src={ME.picture} name={ME.name} className="size-6" />
      <span className="sr-only">You</span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        {lines.map((text, i) => (
          <p key={i} className="text-base leading-normal wrap-anywhere whitespace-pre-wrap">
            {text}
          </p>
        ))}
      </div>
    </div>
  );
}
