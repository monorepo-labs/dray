import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { nameOf } from "../_feed/feed";

const PLAIN = "h-auto min-w-0 justify-start rounded-sm border-0 p-0 text-sm font-normal hover:bg-transparent hover:underline dark:hover:bg-transparent";

/// Who posted, about which task, and when. The two names are one size and
/// weight, told apart by colour alone. `stacked` puts the task under the name.
export default function Byline({ post, stacked, className }: { post: Post; stacked?: boolean; className?: string }) {
  const about = post.bot ? post.task : "pennant";
  return (
    <div className={cn("flex min-w-0 items-baseline gap-2 text-sm text-muted-foreground", className)}>
      <div className={cn("flex min-w-0", stacked ? "flex-1 flex-col items-start" : "items-baseline gap-2")}>
        <Button variant="ghost" className={cn(PLAIN, "shrink-0 text-foreground")}>
          {nameOf(post)}
        </Button>
        {about && (
          <Button variant="ghost" className={cn(PLAIN, "max-w-full shrink")}>
            <span className="truncate">{about}</span>
          </Button>
        )}
      </div>
      <span className="shrink-0 tabular-nums opacity-70">{post.age}</span>
    </div>
  );
}
