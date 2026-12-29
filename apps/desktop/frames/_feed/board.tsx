// Posts on their own, each under what it is.
import { TooltipProvider } from "@/components/ui/tooltip";

import type { Post } from "./data";
import { useFeed, type Start } from "./feed";
import { TimelinePost } from "./timeline";

export type Shown = { caption: string; post: Post };

export default function Board({ columns, start }: { columns: Shown[][]; start?: Start }) {
  const feed = useFeed(columns.flat().map((s) => s.post), start, true);
  return (
    <TooltipProvider>
      <main className="flex items-start gap-8 bg-background p-10 text-foreground">
        {columns.map((column, i) => (
          <div key={i} className="flex w-[580px] shrink-0 flex-col gap-9">
            {column.map(({ caption, post }) => (
              <section key={post.id} className="flex flex-col gap-2.5">
                <h2 className="px-1 text-ui font-medium text-muted-foreground">{caption}</h2>
                <div className="rounded-2xl border border-border">
                  <TimelinePost post={post} feed={feed} />
                </div>
              </section>
            ))}
          </div>
        ))}
      </main>
    </TooltipProvider>
  );
}
