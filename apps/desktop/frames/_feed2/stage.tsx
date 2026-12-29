// One post fills the page, the next one scrolls into its place. Its prompt
// stays open under whatever is written back.
import { useLayoutEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { Empty, Face, Media, nameOf } from "../_feed/feed";
import Shell from "../_feed/shell";
import Byline from "./byline";
import { POSTS, REPLIED } from "./data";
import { Ask, PullRequest, Skip, useFeed, Words, type Feed } from "./feed";
import Foot from "./foot";
import Said from "./said";

export default function Stage({ open = 0 }: { open?: number }) {
  const feed = useFeed(POSTS, REPLIED);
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
                className={cn(
                  "flex h-full snap-start items-center justify-center pr-24 pb-9 pl-8 transition-opacity duration-300",
                  i !== here && "opacity-40",
                  feed.of(post.id).leaving && "opacity-0",
                )}
              >
                {post.picture ? <Pictured post={post} feed={feed} /> : <Spoken post={post} feed={feed} />}
              </section>
            ))}
          </div>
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
        <Byline post={post} stacked className="mt-4 mb-3" />
        <Words post={post} large />
        <PullRequest post={post} className="mt-3" />
        <Said post={post} feed={feed} className="mt-5" />
        <Foot post={post} feed={feed} className="mt-6" />
      </div>
    </article>
  );
}

function Spoken({ post, feed }: { post: Post; feed: Feed }) {
  return (
    <article className="flex w-[600px] flex-col">
      <div className="mb-6 flex items-center gap-3">
        <Face post={post} className="size-14" />
        <Byline post={post} stacked className="flex-1" />
      </div>
      <Words post={post} large />
      <Ask post={post} feed={feed} large className={post.questions ? undefined : "mt-5"} />
      {feed.open(post.id) && post.answers && <Skip post={post} feed={feed} className="mt-1.5 self-end" />}
      <Said post={post} feed={feed} className="mt-6" />
      <Foot post={post} feed={feed} className="mt-6" />
    </article>
  );
}
