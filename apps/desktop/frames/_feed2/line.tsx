// The reply as a line that is always there, set exactly as the "You: …" it
// turns into. Only its words are drawn until the reader is on it.
import { useState } from "react";

import DictateControl from "@/components/composer/DictateControl";
import SendButton from "@/components/composer/SendButton";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { LikeIcon, nameOf } from "../_feed/feed";
import { PullRequest, type Feed } from "./feed";

const noop = () => {};

/// The post's last row: the line on its left edge, and Like and the pull request
/// at the other end, which make way for the mic and Send while it is in use.
export default function Line({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const { draft, liked } = feed.of(post.id);
  const [on, setOn] = useState(false);
  const writing = on || !!draft;
  const send = () => draft.trim() && feed.say(post.id, draft.trim());
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
      className={cn("group/line flex items-start gap-3", className)}
    >
      <label className="relative min-w-0 flex-1 cursor-text py-1">
        <span className={cn("pointer-events-none absolute top-1 left-0 text-base leading-normal text-muted-foreground transition-opacity", !writing && "opacity-70 group-hover/line:opacity-100")}>
          You:
        </span>
        {/* Indented past "You:", so a long reply wraps where the sent one will. */}
        <textarea
          rows={1}
          value={draft}
          placeholder="Reply…"
          aria-label={`Reply to ${nameOf(post)}`}
          onFocus={() => setOn(true)}
          onBlur={() => setOn(false)}
          onChange={(e) => feed.write(post.id, e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
            e.preventDefault();
            send();
          }}
          className={cn(
            "block max-h-48 w-full resize-none bg-transparent indent-[35px] text-base leading-normal outline-none field-sizing-content placeholder:text-muted-foreground",
            !writing && "placeholder:opacity-70 group-hover/line:placeholder:opacity-100",
          )}
        />
      </label>
      {writing ? (
        // Pressing one must not take the caret, or the row swaps under the press.
        <div onMouseDown={(e) => e.preventDefault()} className="flex h-8 shrink-0 items-center gap-1">
          <DictateControl
            state="idle"
            startedAt={null}
            savedAudio={null}
            onStart={noop}
            onStop={noop}
            onCancel={noop}
            onRetry={noop}
            onReveal={noop}
            canAgain={false}
            onAgain={noop}
          />
          <SendButton disabled={!draft.trim()} title="Send" />
        </div>
      ) : (
        <div data-actions="" className="-mr-2 flex h-8 shrink-0 items-center gap-1 text-muted-foreground">
          <PullRequest post={post} className="mr-1" />
          {!feed.open(post.id) && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Button type="button" variant="ghost" size="icon" aria-label="Like" aria-pressed={liked} onClick={() => feed.like(post.id)} className="[&_svg]:size-[18px]">
                  <LikeIcon on={liked} />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Like</TooltipContent>
            </Tooltip>
          )}
        </div>
      )}
    </form>
  );
}
