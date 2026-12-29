// No lines: a face hung in the margin starts each post, and everything it holds
// shares one edge and one width to its right. Space alone parts them.
import { TooltipProvider } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { Empty, Face, Leaving, Media, ReplyBox } from "../_feed/feed";
import Shell from "../_feed/shell";
import Byline from "./byline";
import { POSTS, REPLIED } from "./data";
import { Actions, Ask, PullRequest, ReplyButton, Skip, useFeed, Words, type Feed, type Start } from "./feed";
import Foot from "./foot";
import Line from "./line";
import Said from "./said";

type Looks = { avatar?: boolean; reply?: "line" | "box" };

/// `tall` draws the window as high as the feed, to see every post at once;
/// `avatar` puts the reader's picture where "You:" is; `reply` keeps the
/// input on every post, as a bare line or as C's box.
export default function Timeline({ posts = POSTS, start = REPLIED, still, tall, ...looks }: { posts?: Post[]; start?: Start; still?: boolean; tall?: string } & Looks) {
  const feed = useFeed(posts, start, still);
  return (
    <div className={tall}>
      <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
        {feed.posts.length === 0 ? (
          <Empty />
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto">
            {/* Wider by the face's margin on both sides, so the words are what is centred. */}
            <div className="mx-auto w-full max-w-[688px] pt-3 pb-10">
              {feed.posts.map((post) => (
                <Leaving key={post.id} on={feed.of(post.id).leaving} held={still}>
                  <TimelinePost post={post} feed={feed} {...looks} className="pb-12 px-13" />
                </Leaving>
              ))}
            </div>
          </div>
        )}
      </Shell>
    </div>
  );
}

export function TimelinePost({ post, feed, avatar, reply, className }: { post: Post; feed: Feed; className?: string } & Looks) {
  // An open permission prompt has one row of buttons, and Reply ends it.
  const oneRow = post.permission && feed.open(post.id);
  const skips = reply && post.answers && feed.open(post.id);
  // Its own answer box is above, so the reply stands further off.
  const asking = feed.open(post.id) && !post.permission;
  const { said: sent, answer } = feed.of(post.id);
  const said = sent.length > 0 || answer !== null;
  return (
    <article className={cn("relative px-14", className)}>
      <Face post={post} className="absolute top-0.5 left-0 size-10" />
      <div className="flex items-center gap-4">
        <Byline post={post} className="flex-1" />
        {reply === "box" && <PullRequest post={post} className="shrink-0" />}
      </div>
      <div className="mt-0.5">
        <Words post={post} />
      </div>
      <Ask post={post} feed={feed} className={post.questions ? "mt-0.5" : "mt-3"}>
        {!reply && <ReplyButton post={post} feed={feed} className="size-7" />}
      </Ask>
      {skips && <Skip post={post} feed={feed} className="mt-1.5 -mr-2.5 ml-auto flex" />}
      {post.picture && (
        <div className="relative mt-3 overflow-hidden rounded-2xl after:pointer-events-none after:absolute after:inset-0 after:rounded-2xl after:ring-1 after:ring-hairline-strong after:ring-inset">
          <Media post={post} bare />
        </div>
      )}
      <Said post={post} feed={feed} avatar={avatar} className="mt-4 gap-2" />
      {reply === "box" ? (
        <Foot post={post} feed={feed} small className={asking ? "mt-4" : "mt-3"} />
      ) : reply === "line" ? (
        <Line post={post} feed={feed} className={said || skips ? "mt-1" : "mt-3"} />
      ) : (
        <>
          {!oneRow && <Actions post={post} feed={feed} className="mt-1.5" />}
          <ReplyBox post={post} feed={feed} className={oneRow ? "mt-3" : "mt-1.5"} />
        </>
      )}
    </article>
  );
}

/// Posts on their own, each under what has just been done to it.
export function Board({ columns, start }: { columns: { caption: string; post: Post }[][]; start: Start }) {
  const feed = useFeed(columns.flat().map((c) => c.post), start, true);
  return (
    <TooltipProvider>
      <main className="flex items-start gap-6 bg-background p-10 text-foreground">
        {columns.map((column, i) => (
          <div key={i} className="flex w-[632px] shrink-0 flex-col gap-10">
            {column.map(({ caption, post }) => (
              <section key={post.id} className="flex flex-col gap-4">
                <h2 className="text-ui text-muted-foreground">{caption}</h2>
                <TimelinePost post={post} feed={feed} className="pr-0" />
              </section>
            ))}
          </div>
        ))}
      </main>
    </TooltipProvider>
  );
}
