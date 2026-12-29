// Posts on their own, each at one moment and under what it shows.
import { TooltipProvider } from "@/components/ui/tooltip";

import type { Post } from "../_feed/data";
import { Leaving } from "../_feed/feed";
import { useFeed, type Start } from "../_feed2/feed";
import type { Begun } from "../_feed3/questions";
import SizedPost from "./post";
import { EVEN } from "./size";

export default function Board({ columns, start = {}, begun = {} }: { columns: { caption: string; post: Post }[][]; start?: Start; begun?: Record<string, Begun> }) {
  const feed = useFeed(columns.flat().map((c) => c.post), start, true);
  return (
    <TooltipProvider>
      <main className="flex items-start gap-6 bg-background p-10 text-foreground">
        {columns.map((column, i) => (
          <div key={i} className="flex w-[600px] shrink-0 flex-col gap-12">
            {column.map(({ caption, post }) => (
              <section key={post.id} className="flex flex-col gap-4">
                <h2 className="px-3.5 text-ui text-muted-foreground">{caption}</h2>
                <Leaving on={feed.of(post.id).leaving}>
                  <SizedPost post={post} feed={feed} size={EVEN} begun={begun[post.id]} />
                </Leaving>
              </section>
            ))}
          </div>
        ))}
      </main>
    </TooltipProvider>
  );
}
