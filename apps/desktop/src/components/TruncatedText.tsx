import { useRef, useState } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/// Whether an element's text is cut short by its own `truncate`.
export function isTruncated(el: HTMLElement | null): boolean {
  return !!el && el.scrollWidth > el.clientWidth;
}

/// One line of text that truncates, and shows itself whole in a tooltip only
/// while it is actually cut short. Measured as the tooltip asks to open, so a
/// resize between hovers is always read fresh.
export default function TruncatedText({
  text,
  className,
  side,
}: {
  text: string;
  className?: string;
  side?: "top" | "right" | "bottom" | "left";
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <Tooltip open={open} onOpenChange={(next) => setOpen(next && isTruncated(ref.current))}>
      <TooltipTrigger asChild>
        <span ref={ref} className={cn("truncate", className)}>
          {text}
        </span>
      </TooltipTrigger>
      <TooltipContent side={side} className="wrap-break-word">
        {text}
      </TooltipContent>
    </Tooltip>
  );
}
