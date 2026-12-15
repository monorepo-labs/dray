import { useRef, useState } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/// Whether an element's text is cut short, by `truncate` across or by a
/// line clamp down.
export function isTruncated(el: HTMLElement | null): boolean {
  return !!el && (el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight);
}

/// Text that truncates after `lines` lines, and shows itself whole in a
/// tooltip only while it is actually cut short. Measured as the tooltip asks
/// to open, so a resize between hovers is always read fresh.
export default function TruncatedText({
  text,
  lines = 1,
  className,
  side,
}: {
  text: string;
  lines?: 1 | 2;
  className?: string;
  side?: "top" | "right" | "bottom" | "left";
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <Tooltip open={open} onOpenChange={(next) => setOpen(next && isTruncated(ref.current))}>
      <TooltipTrigger asChild>
        <span
          ref={ref}
          // `wrap-anywhere`, so a name with no hyphen or slash to break at still
          // takes its second line rather than running out of the row.
          className={cn(lines === 1 ? "truncate" : "line-clamp-2 wrap-anywhere", className)}
        >
          {text}
        </span>
      </TooltipTrigger>
      <TooltipContent side={side} className="wrap-break-word">
        {text}
      </TooltipContent>
    </Tooltip>
  );
}
