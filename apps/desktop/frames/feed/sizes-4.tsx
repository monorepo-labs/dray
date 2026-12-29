import { TooltipProvider } from "@/components/ui/tooltip";

import { MIGRATE, NUMBERS, PRICING, REMINDERS } from "../_feed2/data";
import { useFeed } from "../_feed2/feed";
import SizedPost from "../_feed5/post";
import { MEDIUM, ROOMY, SNUG, type Size } from "../_feed5/sizes";

export const frame = { id: "wbI96", title: "A4 Sizes: snug, medium, roomy", width: 1960, of: "frame:feed/timeline" };

const POSTS = [MIGRATE, PRICING, REMINDERS, NUMBERS];
const START = { [MIGRATE.id]: { replying: true, draft: "Is this the staging database?" } };

function Version({ size }: { size: Size }) {
  const feed = useFeed(POSTS, START, true);
  // Like wears its hover here, or a ghost button's height could not be compared.
  return (
    <section className="flex w-[600px] shrink-0 flex-col gap-12 [&_[aria-label=Like]]:bg-muted/50">
      <header className="px-3.5">
        <h2 className="text-base font-medium">{size.name}</h2>
        <p className="text-ui text-muted-foreground">{size.heights}</p>
      </header>
      {feed.posts.map((post) => (
        <SizedPost key={post.id} post={post} feed={feed} size={size} begun={post.questions && { picked: ["Under $50"] }} />
      ))}
    </section>
  );
}

export default function Frame() {
  return (
    <TooltipProvider>
      <main className="flex items-start gap-10 bg-background p-10 text-foreground">
        <Version size={SNUG} data-mirror-edits={{
          "[migrate] SizedPost #WQv3x7M6E9 / Permission #FwzSxPAn0C / [once] Allow #4VlZEAtszK / Button with {option.label} #KFJ8OMMnxN": {
            className: "h-9",
          },
        }} />
        <Version size={MEDIUM} />
        <Version size={ROOMY} />
      </main>
    </TooltipProvider>
  );
}
