// One post at a given size.
import { useRef, useState } from "react";
import { Check, Heart, Reply } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { PermissionOption, Question } from "@/types/events";

import type { Post } from "../_feed/data";
import { Face, Media, ReplyBox } from "../_feed/feed";
import Byline from "../_feed2/byline";
import { PullRequest, Words, type Feed } from "../_feed2/feed";
import Said from "../_feed2/said";
import type { Begun } from "../_feed3/questions";
import { questionOf } from "../_feed3/timeline";
import type { Size } from "./sizes";

/// What a post holds to read or pick from.
const ROW = "flex h-auto w-full items-start justify-start gap-2.5 rounded-lg border border-transparent bg-muted/50 text-left text-sm font-normal whitespace-normal";
const PICK = cn(ROW, "shadow-none transition-colors hover:bg-muted active:translate-y-0! disabled:opacity-100");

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
  return (
    <>
      <p className={cn(ROW, size.row, "block overflow-x-auto font-mono text-ui leading-5 whitespace-pre")}>{command}</p>
      {feed.open(post.id) && (
        <div className="flex gap-1.5">
          {options.map((option) => (
            <Allow key={option.id} option={option} onPick={() => feed.answer(post.id, option.label)} />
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
                  className="text-muted-foreground"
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

function Allow({ option, onPick }: { option: PermissionOption; onPick: () => void }) {
  const label = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const variant = option.kind === "once" ? "default" : option.kind === "deny" ? "destructive" : "outline";
  // Only a label that was cut says itself again.
  const cut = () => !!label.current && label.current.scrollWidth > label.current.clientWidth;
  return (
    <Tooltip open={open} onOpenChange={(to) => setOpen(to && cut())}>
      <TooltipTrigger asChild>
        <Button variant={variant} onClick={onPick} className={variant === "outline" ? "min-w-0 shrink" : undefined}>
          <span ref={label} className="truncate">
            {option.label}
          </span>
        </Button>
      </TooltipTrigger>
      <TooltipContent className="max-w-md wrap-anywhere">{option.label}</TooltipContent>
    </Tooltip>
  );
}

function Questions({ question, size, begun, onAnswer }: { question: Question; size: Size; begun?: Begun; onAnswer: (answer: string) => void }) {
  const [picked, setPicked] = useState<string[]>(begun?.picked ?? []);
  const [text, setText] = useState(begun?.text ?? "");
  const many = question.multiSelect;
  const typed = text.trim();
  const all = [...question.options.map((o) => o.label).filter((l) => picked.includes(l)), ...(typed ? [typed] : [])];
  const send = () => all.length && onAnswer(all.join(", "));
  const pick = (label: string) =>
    many ? setPicked((on) => (on.includes(label) ? on.filter((l) => l !== label) : [...on, label])) : onAnswer(label);
  return (
    <>
      <div className={cn("flex flex-col", size.rows)}>
        {question.options.map(({ label, description }) => {
          const on = picked.includes(label);
          return (
            <Button
              key={label}
              variant="secondary"
              role={many ? "checkbox" : undefined}
              aria-checked={many ? on : undefined}
              onClick={() => pick(label)}
              className={cn(PICK, size.row, on && "bg-muted")}
            >
              {many && <Tick on={on} />}
              <span className="min-w-0 flex-1">
                <span className="font-medium">{label}</span>
                {description && <span className="ml-2 text-muted-foreground">{description}</span>}
              </span>
            </Button>
          );
        })}
        {question.freeText && (
          <label className={cn(PICK, size.row, "cursor-text focus-within:bg-muted", typed && "bg-muted")}>
            {many && <Tick on={!!typed} />}
            <textarea
              rows={1}
              value={text}
              placeholder="Something else…"
              aria-label="Another answer"
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                send();
              }}
              className="max-h-40 min-w-0 flex-1 resize-none bg-transparent outline-none field-sizing-content placeholder:text-muted-foreground"
            />
            {!many && typed && (
              <Button size="xs" onClick={send} className="-my-0.5 -mr-1.5 animate-in fade-in">
                Answer
              </Button>
            )}
          </label>
        )}
      </div>
      <div className="flex gap-1.5">
        {many && (
          <Button disabled={!all.length} onClick={send} className="min-w-20">
            Answer
          </Button>
        )}
        <Button variant="ghost" onClick={() => onAnswer("Skipped")} className={cn("font-normal text-muted-foreground", size.skip)}>
          Skip
        </Button>
      </div>
    </>
  );
}

function Tick({ on }: { on: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-[5px] border border-foreground/25 transition-colors",
        on && "border-primary bg-primary text-primary-foreground",
      )}
    >
      {on && <Check strokeWidth={3} className="size-3!" />}
    </span>
  );
}

const WIDE = "flex-1 gap-2 overflow-hidden px-0 transition-[flex-grow,background-color] duration-200 ease-out";

/// Like and Reply across the post. Reply opens the box in its own place and Like
/// folds to its heart. A permission prompt has only the box, a question nothing.
function Actions({ post, feed, size }: Part) {
  const { liked, replying, draft } = feed.of(post.id);
  const question = !!(post.answers || post.questions);
  if (feed.open(post.id) && (question || !replying)) return null;
  return (
    <div data-actions="" className="flex items-center gap-1.5">
      {!feed.open(post.id) && (
        <Button variant="ghost" aria-label="Like" aria-pressed={liked} onClick={() => feed.like(post.id)} className={cn(WIDE, size.wide, replying && ["grow-0", size.folded])}>
          <Heart key={String(liked)} className={cn("fill-current", liked ? "animate-in text-destructive duration-300 zoom-in-50" : "text-muted-foreground")} />
          {!replying && (liked ? "Liked" : "Like")}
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
      ) : question ? null : (
        <Button variant="ghost" onClick={() => feed.reply(post.id)} className={cn(WIDE, size.wide)}>
          <Reply className="text-muted-foreground" />
          Reply
        </Button>
      )}
    </div>
  );
}
