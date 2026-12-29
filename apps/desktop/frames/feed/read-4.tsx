import { MailOpen, Reply } from "lucide-react";

import { TooltipProvider } from "@/components/ui/tooltip";

import { Leaving } from "../_feed/feed";
import { CSV, NUMBERS } from "../_feed2/data";
import { useFeed } from "../_feed2/feed";
import { Glyphs } from "../_feed6/glyphs";
import SizedPost from "../_feed6/post";
import { ReadPlace } from "../_feed6/read";
import { EVEN } from "../_feed6/size";

export const frame = { id: "Mr4Kx", title: "A4 Mark as read, two ways", width: 1304, of: "frame:feed/timeline" };

const POSTS = [NUMBERS, CSV];

function Way({ caption, place }: { caption: string; place: "row" | "line" }) {
  const feed = useFeed(POSTS, {}, true);
  return (
    <ReadPlace value={place}>
      <section className="flex w-[600px] shrink-0 flex-col gap-6">
        <h2 className="px-3.5 text-ui text-muted-foreground">{caption}</h2>
        <div>
          {feed.posts.map((post) => (
            <Leaving key={post.id} on={feed.of(post.id).leaving}>
              <SizedPost post={post} feed={feed} size={EVEN} className="pb-12" />
            </Leaving>
          ))}
        </div>
      </section>
    </ReadPlace>
  );
}

export default function Frame() {
  return (
    <TooltipProvider>
      {/* The icons it was compared with, before the filled ones. */}
      <Glyphs value={{ Reply, Read: MailOpen }}>
        <main className="flex items-start gap-6 bg-background p-10 pb-0 text-foreground">
          <Way caption="A. A button after Reply" place="row" />
          <Way caption="B. An icon at the end of the name line" place="line" />
        </main>
      </Glyphs>
    </TooltipProvider>
  );
}
