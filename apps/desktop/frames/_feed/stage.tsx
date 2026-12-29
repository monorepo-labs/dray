// One post fills the page, the next one scrolls into its place. A picture gets
// the room of a picture; a post without one is set as large as a headline.
import { useLayoutEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import { POSTS, type Post } from "./data";
import { Ask, Byline, Empty, Face, LikeIcon, likes, Media, Minute, nameOf, PrLine, ReplyBox, Said, useFeed, Words, type Feed } from "./feed";
import Shell from "./shell";

export default function Stage({ posts = POSTS, open = 0 }: { posts?: Post[]; open?: number }) {
  const feed = useFeed(posts);
  const scroller = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState(open);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.clientHeight * open;
  }, [open]);
  const here = Math.min(at, feed.posts.length - 1);
  return (
    <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
      {feed.posts.length === 0 ? (
        <Empty />
      ) : (
        <div className="relative flex min-h-0 flex-1">
          <div
            ref={scroller}
            onScroll={(e) => setAt(Math.round(e.currentTarget.scrollTop / e.currentTarget.clientHeight))}
            className="min-h-0 flex-1 snap-y snap-mandatory overflow-y-auto [scrollbar-width:none]"
          >
            {feed.posts.map((post, i) => (
              <section
                key={post.id}
                className={cn("flex h-full snap-start items-center justify-center pr-24 pb-9 pl-8 transition-opacity duration-300", i !== here && "opacity-40", feed.of(post.id).leaving && "opacity-0")}
              >
                {post.picture ? <Pictured post={post} feed={feed} /> : <Spoken post={post} feed={feed} />}
              </section>
            ))}
          </div>
          {/* Who is waiting, in order: the way to any one of them. */}
          <nav className="absolute top-1/2 right-5 flex -translate-y-1/2 flex-col gap-1.5">
            {feed.posts.map((post, i) => (
              <Tooltip key={post.id}>
                <TooltipTrigger asChild>
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={post.task ?? nameOf(post)}
                    aria-current={i === here}
                    onClick={() => scroller.current?.children[i].scrollIntoView({ behavior: "smooth" })}
                    className={cn("size-10 transition-opacity", i === here ? "bg-sidebar-accent" : "opacity-45 hover:opacity-100")}
                  >
                    <Face post={post} className="size-7" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent side="left">{post.task ?? nameOf(post)}</TooltipContent>
              </Tooltip>
            ))}
          </nav>
        </div>
      )}
    </Shell>
  );
}

function Pictured({ post, feed }: { post: Post; feed: Feed }) {
  return (
    <article className="flex w-full items-center gap-9">
      <div className="min-w-0 flex-1">
        <Media post={post} ratio={0.64} />
      </div>
      <div className="flex w-[316px] shrink-0 flex-col">
        <Face post={post} className="size-14" />
        <Byline post={post} stacked className="mt-4" />
        <Words post={post} className="mt-3 [&_p]:text-lg! [&_p]:leading-relaxed!" />
        <PrLine post={post} className="mt-3" />
        <Said post={post} feed={feed} className="mt-5" />
        <Foot post={post} feed={feed} className="mt-6" />
      </div>
    </article>
  );
}

function Spoken({ post, feed }: { post: Post; feed: Feed }) {
  return (
    <article className="flex w-[600px] flex-col">
      <div className="flex items-center gap-3">
        <Face post={post} className="size-14" />
        <Byline post={post} stacked className="flex-1" />
      </div>
      <Words post={post} className="mt-6 [&_p]:text-2xl! [&_p]:leading-snug! [&_p]:tracking-tight" />
      <Ask post={post} feed={feed} large className="mt-6" />
      <Said post={post} feed={feed} className="mt-5" />
      <Foot post={post} feed={feed} className="mt-6" />
    </article>
  );
}

/// The reply box is always open here: there is only one post to write to.
function Foot({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const m = feed.of(post.id);
  return (
    <div className={cn("flex items-center gap-2", className)}>
      {likes(post, feed) && (
        <Button variant="outline" size="icon" aria-label="Like" aria-pressed={m.liked} onClick={() => feed.like(post.id)} className="size-11 rounded-2xl [&_svg]:size-5">
          <LikeIcon on={m.liked} />
        </Button>
      )}
      <ReplyBox post={post} feed={feed} always className="min-w-0 flex-1" />
      {m.left !== null && <Minute left={m.left} />}
    </div>
  );
}
