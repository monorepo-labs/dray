// A permission prompt in the app's own small buttons, its command on a row as
// high as a question's option.
import { useRef, useState } from "react";
import { Reply } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { PermissionOption } from "@/types/events";

import type { Post } from "../_feed/data";
import type { Feed } from "../_feed2/feed";
import { ROW } from "./row";

/// Always one line: a rule carries its own command, so it is what gives way.
export default function Permission({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const { command, options } = post.permission!;
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <p className={cn(ROW, "block cursor-auto overflow-x-auto font-mono text-xs leading-[18px] whitespace-pre select-text")}>{command}</p>
      {feed.open(post.id) && (
        <div className="flex gap-1.5">
          {options.map((option) => (
            <Answer key={option.id} option={option} onPick={() => feed.answer(post.id, option.label)} />
          ))}
          {/* Without this the press blurs an empty box shut and the click opens it again. */}
          <span className="flex shrink-0" onMouseDown={(e) => e.preventDefault()}>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  size="icon-sm"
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
    </div>
  );
}

const VARIANT = { once: "default", deny: "destructive" } as const;

function Answer({ option, onPick }: { option: PermissionOption; onPick: () => void }) {
  const label = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const variant = option.kind === "once" || option.kind === "deny" ? VARIANT[option.kind] : "outline";
  // What is being granted for good has to be readable whole, so only a label
  // that was cut says itself again.
  const cut = () => !!label.current && label.current.scrollWidth > label.current.clientWidth;
  return (
    <Tooltip open={open} onOpenChange={(to) => setOpen(to && cut())}>
      <TooltipTrigger asChild>
        <Button size="sm" variant={variant} onClick={onPick} className={variant === "outline" ? "min-w-0 shrink" : undefined}>
          <span ref={label} className="truncate">
            {option.label}
          </span>
        </Button>
      </TooltipTrigger>
      <TooltipContent className="max-w-md wrap-anywhere">{option.label}</TooltipContent>
    </Tooltip>
  );
}
