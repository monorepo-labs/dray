// One post at a given size. A copy, since an edit to A4 Sizes' own markup drops
// what was changed by hand on its canvas.
import { useContext, useRef, useState } from "react";
import { Heart } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { PermissionOption } from "@/types/events";

import type { Post } from "../_feed/data";
import { asks, Face, Media, ReplyBox } from "../_feed/feed";
import Byline from "../_feed2/byline";
import { PullRequest, Words, type Feed } from "../_feed2/feed";
import Said from "../_feed2/said";
import type { Begun } from "../_feed3/questions";
import { questionOf } from "../_feed3/timeline";
import { Glyphs } from "./glyphs";
import Questions, { ROW } from "./questions";
import MarkRead from "./read";
import type { Size } from "./size";

type Part = { post: Post; feed: Feed; size: Size };

export default function SizedPost({ post, feed, size, begun, className }: Part & { begun?: Begun; className?: string }) {
  const question = questionOf(post);
  const open = feed.open(post.id);
  return (
    <article className={cn("relative w-full max-w-[600px] pr-3.5 pl-[66px]", className)}>
      <Face post={post} className="absolute top-0.5 left-3.5 size-10" />
      <div className="flex items-center gap-4">
        <Byline post={post} className="flex-1" />
        <PullRequest post={post} className="shrink-0" />
        <MarkRead post={post} feed={feed} place="line" />
      </div>
      <div className={cn("mt-0.5 flex flex-col", size.parts)}>
        <Words post={question ? { ...post, text: question.question } : post} />
        {question && open && <Questions question={question} size={size} begun={begun} onAnswer={(a) => feed.answer(post.id, a)} />}
        {post.permission && <Permission post={post} feed={feed} size={size} />}
        {post.picture && (
          <div className="relative overflow-hidden rounded-2xl after:pointer-events-none after:absolute after:inset-0 after:rounded-2xl after:ring-1 after:ring-hairline-strong after:ring-inset">
            <Media post={post} bare />
          </div>
        )}
        <Said post={post} feed={feed} className="gap-2" />
        <Actions post={post} feed={feed} size={size} />
      </div>
    </article>
  );
}

/// Always one line: a rule carries its own command, so it is what gives way.
function Permission({ post, feed, size }: Part) {
  const { command, options } = post.permission!;
  const { Reply } = useContext(Glyphs);
  return (
    <>
      <p className={cn(ROW, size.row, "block overflow-x-auto font-mono text-ui leading-5 whitespace-pre")}>{command}</p>
      {feed.open(post.id) && (
        <div className="flex gap-1.5">
          {options.map((option) => (
            <Allow
              key={option.id}
              option={option}
              size={size}
              onPick={() => {
                // Unsent text would hold the post here for good, with no box to clear it in.
                feed.write(post.id, "");
                feed.answer(post.id, option.label);
              }}
            />
          ))}
          {/* Without this the press blurs an empty box shut and the click opens it again. */}
          <span className="flex shrink-0" onMouseDown={(e) => e.preventDefault()}>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  size="icon"
                  variant="ghost"
                  aria-label="Reply"
                  aria-expanded={feed.of(post.id).replying}
                  onClick={() => feed.reply(post.id)}
                  className={cn("text-muted-foreground", size.icon)}
                >
                  <Reply />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Reply</TooltipContent>
            </Tooltip>
          </span>
        </div>
      )}
    </>
  );
}

function Allow({ option, size, onPick }: { option: PermissionOption; size: Size; onPick: () => void }) {
  const label = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const variant = option.kind === "once" ? "default" : option.kind === "deny" ? "destructive" : "outline";
  // Only a label that was cut says itself again.
  const cut = () => !!label.current && label.current.scrollWidth > label.current.clientWidth;
  return (
    <Tooltip open={open} onOpenChange={(to) => setOpen(to && cut())}>
      <TooltipTrigger asChild>
        <Button variant={variant} onClick={onPick} className={cn(size.button, variant === "outline" && "min-w-0 shrink")}>
          <span ref={label} className="truncate">
            {option.label}
          </span>
        </Button>
      </TooltipTrigger>
      <TooltipContent className="max-w-md wrap-anywhere">{option.label}</TooltipContent>
    </Tooltip>
  );
}

/// Like, Reply and Mark as read side by side at the post's left edge. Like hangs
/// out by its own padding, so with no fill its heart lines up with the words.
/// Reply opens the box in its own place and Like folds to its heart. An open permission prompt has
/// only the box. A question, and anything answered, has nothing.
export function Actions({ post, feed, size }: Part) {
  const { Reply } = useContext(Glyphs);
  const { liked, replying, draft } = feed.of(post.id);
  const prompt = asks(post);
  if (prompt && !(post.permission && feed.open(post.id) && replying)) return null;
  return (
    <div data-actions="" className="flex items-center gap-1.5">
      {!prompt && (
        <Button variant="ghost" aria-label="Like" aria-pressed={liked} onClick={() => feed.like(post.id)} className={cn("-ml-2.5", size.wide, replying && size.folded)}>
          <Heart key={String(liked)} className={cn("fill-current", liked ? "animate-in text-destructive duration-300 zoom-in-50" : "text-muted-foreground")} />
          {!replying && "Like"}
        </Button>
      )}
      {replying ? (
        <div
          className="min-w-0 flex-1"
          // Pressing the mic or Send must not count as leaving the box.
          onMouseDown={(e) => !(e.target as HTMLElement).closest("input") && e.preventDefault()}
          // The window losing focus blurs it too, and keeps it the active element.
          onBlur={(e) => !draft.trim() && document.activeElement !== e.target && feed.reply(post.id)}
          onKeyDown={(e) => e.key === "Escape" && feed.reply(post.id)}
        >
          <ReplyBox post={post} feed={feed} className={cn("py-0 [&_input]:text-sm!", size.box)} />
        </div>
      ) : (
        <Button variant="ghost" onClick={() => feed.reply(post.id)} className={size.wide}>
          <Reply className="text-muted-foreground" />
          Reply
        </Button>
      )}
      {!replying && <MarkRead post={post} feed={feed} place="row" size={size} />}
    </div>
  );
}
