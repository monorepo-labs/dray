// The timeline with two wide buttons under each post, and every question's
// answers as filled rows.
import { TooltipProvider } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { Question } from "@/types/events";

import type { Post } from "../_feed/data";
import { Empty, Face, Leaving, Media } from "../_feed/feed";
import Shell from "../_feed/shell";
import Byline from "../_feed2/byline";
import { POSTS, REPLIED } from "../_feed2/data";
import { PullRequest, useFeed, Words, type Feed, type Start } from "../_feed2/feed";
import Said from "../_feed2/said";
import Actions from "./actions";
import Permission from "./permission";
import Questions, { type Begun } from "./questions";

/// Both of the feed's kinds of question in the shape the app gets them in.
export const questionOf = (post: Post): Question | undefined =>
  post.questions?.[0] ??
  (post.answers && {
    question: post.text!,
    header: null,
    multiSelect: false,
    freeText: true,
    options: post.answers.map((a) => ({ ...a, preview: null })),
  });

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
                <TimelinePost post={post} feed={feed} className="px-13 pb-12" />
              </Leaving>
            ))}
          </div>
        </div>
      )}
    </Shell>
  );
}

/// 600px at most, 520px of it for what the post holds. The face hangs in the
/// rest, with the same margin left over on both sides. The widths are set here,
/// over the caller's own: its markup is what the hand-made edits on the A3
/// Timeline are found by.
export function TimelinePost({ post, feed, begun, className }: { post: Post; feed: Feed; begun?: Begun; className?: string }) {
  const question = questionOf(post);
  return (
    <article className={cn("relative w-full max-w-[600px]", className, "pr-3.5 pl-[66px]")}>
      <Face post={post} className="absolute top-0.5 left-3.5 size-10" />
      <div className="flex items-center gap-4">
        <Byline post={post} className="flex-1" />
        <PullRequest post={post} className="shrink-0" />
      </div>
      <div className="mt-0.5">
        <Words post={question ? { ...post, text: question.question } : post} />
      </div>
      {question ? (
        feed.open(post.id) && <Questions question={question} begun={begun} onAnswer={(a) => feed.answer(post.id, a)} className="mt-3" />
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

/// Posts on their own, each at one moment.
export function Board({ columns, start = {}, begun = {} }: { columns: { caption: string; post: Post }[][]; start?: Start; begun?: Record<string, Begun> }) {
  const feed = useFeed(columns.flat().map((c) => c.post), start, true);
  return (
    <TooltipProvider>
      <main className="flex items-start gap-6 bg-background p-10 text-foreground">
        {columns.map((column, i) => (
          <div key={i} className="flex w-[600px] shrink-0 flex-col gap-10">
            {column.map(({ caption, post }) => (
              <section key={post.id} className="flex flex-col gap-4">
                <h2 className="px-3.5 text-ui text-muted-foreground">{caption}</h2>
                <TimelinePost post={post} feed={feed} begun={begun[post.id]} />
              </section>
            ))}
          </div>
        ))}
      </main>
    </TooltipProvider>
  );
}
