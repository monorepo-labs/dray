// Three columns of cards. The pictures lead, and everything waiting is in view
// at once.
import { useState } from "react";

import { POSTS, type Post } from "./data";
import { Actions, Ask, Byline, Empty, Face, Leaving, Media, PrLine, ReplyBox, Said, useFeed, Words, type Feed } from "./feed";
import Shell from "./shell";

/// Rough heights, to put each new post in the shortest column. A post keeps its
/// column, so one leaving only moves what is under it.
const height = (p: Post) => 130 + (p.picture ? 230 : 0) + (p.answers ? 130 : 0) + (p.permission ? 100 : 0) + (p.text ? 40 : 0);

function columnsOf(posts: Post[]): string[][] {
  const columns: string[][] = [[], [], []];
  const tall = [0, 0, 0];
  for (const post of posts) {
    const at = tall.indexOf(Math.min(...tall));
    columns[at].push(post.id);
    tall[at] += height(post);
  }
  return columns;
}

export default function Wall({ posts = POSTS }: { posts?: Post[] }) {
  const feed = useFeed(posts);
  const [columns] = useState(() => columnsOf(posts));
  return (
    <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
      {feed.posts.length === 0 ? (
        <Empty />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto grid w-full max-w-[1180px] grid-cols-3 items-start gap-4 px-6 pt-2 pb-8">
            {columns.map((ids, i) => (
              <div key={i} className="flex min-w-0 flex-col">
                {feed.posts
                  .filter((p) => ids.includes(p.id))
                  .map((post) => (
                    <Leaving key={post.id} on={feed.of(post.id).leaving}>
                      <Card post={post} feed={feed} />
                    </Leaving>
                  ))}
              </div>
            ))}
          </div>
        </div>
      )}
    </Shell>
  );
}

function Card({ post, feed }: { post: Post; feed: Feed }) {
  return (
    // The gap is inside what folds, or a card leaving would drop it at the end.
    <div className="pb-4">
      <article className="overflow-hidden rounded-2xl bg-card shadow-[var(--shadow-raised-card,var(--shadow-card))]">
        <Media post={post} bare />
        <div className="flex flex-col p-4 pb-2.5">
          <div className="flex items-center gap-2.5">
            <Face post={post} className="size-9" />
            <Byline post={post} stacked className="flex-1" />
          </div>
          <Words post={post} className="mt-3 leading-normal" />
          <Ask post={post} feed={feed} className="mt-3" />
          <PrLine post={post} className="mt-2.5" />
          <Said post={post} feed={feed} className="mt-3" />
          <Actions post={post} feed={feed} className="mt-2 -ml-[9px]" />
          <ReplyBox post={post} feed={feed} className="mt-1.5 mb-1.5" />
        </div>
      </article>
    </div>
  );
}
