// One column, newest first, a hairline between posts. The words lead.
import { cn } from "@/lib/utils";

import { POSTS, type Post } from "./data";
import { Actions, Ask, Byline, Empty, Face, Leaving, Media, PrLine, ReplyBox, Said, useFeed, Words, type Feed, type Start } from "./feed";
import Shell from "./shell";

export default function Timeline({ posts = POSTS, start, still }: { posts?: Post[]; start?: Start; still?: boolean }) {
  const feed = useFeed(posts, start, still);
  return (
    <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
      {feed.posts.length === 0 ? (
        <Empty />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-[640px] pb-16">
            {feed.posts.map((post, i) => (
              <Leaving key={post.id} on={feed.of(post.id).leaving} held={still}>
                <TimelinePost post={post} feed={feed} className={cn(i > 0 && "border-t border-border")} />
              </Leaving>
            ))}
          </div>
        </div>
      )}
    </Shell>
  );
}

export function TimelinePost({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  return (
    <article className={cn("flex gap-3.5 px-4 pt-5 pb-3", className)}>
      <Face post={post} className="size-10" />
      <div className="flex min-w-0 flex-1 flex-col">
        <Byline post={post} />
        <Words post={post} className="mt-0.5" />
        <Ask post={post} feed={feed} className="mt-3" />
        {post.picture && (
          <div className="mt-3">
            <Media post={post} />
          </div>
        )}
        <PrLine post={post} className="mt-3" />
        <Said post={post} feed={feed} className="mt-3" />
        <Actions post={post} feed={feed} className="mt-2 -ml-[9px]" />
        <ReplyBox post={post} feed={feed} className="mt-1.5 mb-2" />
      </div>
    </article>
  );
}
