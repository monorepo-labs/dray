// The third round's timeline with Like and Reply as ghost buttons. A copy, since
// an edit to that one's own markup drops what was changed by hand on its canvas.
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { Empty, Face, Leaving, Media } from "../_feed/feed";
import Shell from "../_feed/shell";
import Byline from "../_feed2/byline";
import { POSTS, REPLIED } from "../_feed2/data";
import { PullRequest, useFeed, Words, type Feed, type Start } from "../_feed2/feed";
import Said from "../_feed2/said";
import Permission from "../_feed3/permission";
import Questions from "../_feed3/questions";
import { questionOf } from "../_feed3/timeline";
import Actions from "./actions";

export default function Timeline({ posts = POSTS, start = REPLIED }: { posts?: Post[]; start?: Start }) {
  const feed = useFeed(posts, start);
  return (
    <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
      {feed.posts.length === 0 ? (
        <Empty />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-[600px] pt-3 pb-10">
            {feed.posts.map((post) => (
              <Leaving key={post.id} on={feed.of(post.id).leaving}>
                <TimelinePost post={post} feed={feed} className="pb-12" />
              </Leaving>
            ))}
          </div>
        </div>
      )}
    </Shell>
  );
}

/// 600px at most, 520px of it for what the post holds. The face hangs in the
/// rest, with the same margin left over on both sides.
export function TimelinePost({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const question = questionOf(post);
  return (
    <article className={cn("relative w-full max-w-[600px] pr-3.5 pl-[66px]", className)}>
      <Face post={post} className="absolute top-0.5 left-3.5 size-10" />
      <div className="flex items-center gap-4">
        <Byline post={post} className="flex-1" />
        <PullRequest post={post} className="shrink-0" />
      </div>
      <div className="mt-0.5">
        <Words post={question ? { ...post, text: question.question } : post} />
      </div>
      {question ? (
        feed.open(post.id) && <Questions question={question} onAnswer={(a) => feed.answer(post.id, a)} className="mt-3" />
      ) : (
        post.permission && <Permission post={post} feed={feed} className="mt-3" />
      )}
      {post.picture && (
        <div className="relative mt-3 overflow-hidden rounded-2xl after:pointer-events-none after:absolute after:inset-0 after:rounded-2xl after:ring-1 after:ring-hairline-strong after:ring-inset">
          <Media post={post} bare />
        </div>
      )}
      <Said post={post} feed={feed} className="mt-4 gap-2" />
      <Actions post={post} feed={feed} className="mt-3" />
    </article>
  );
}
