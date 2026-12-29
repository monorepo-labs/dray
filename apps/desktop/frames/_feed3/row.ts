import { buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/// A filled row at the app's own small button: its corners, text and padding
/// come from there. `min-h-7` is that button's `h-7`, left free to grow so a
/// long answer can wrap.
export const ROW = cn(
  buttonVariants({ variant: null, size: "sm" }),
  "h-auto min-h-7 w-full items-start justify-start bg-muted/50 py-1 text-left leading-[18px] font-normal whitespace-normal",
);
