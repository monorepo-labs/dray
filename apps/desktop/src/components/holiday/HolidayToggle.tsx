import { Snowflake } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { setHolidayMode, useHolidayMode } from "@/hooks/useHoliday";

/// The snowflake that turns holiday mode off and on. The flake, not its box,
/// lines up with the logo, so the box starts its own margin to the left.
///
/// Bare until hovered. The night snow is mid grey, so the flake is white there
/// with a little dark under it.
export default function HolidayToggle() {
  const on = useHolidayMode();
  const say = on ? "Turn off holiday mode" : "Turn on holiday mode";
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={say}
          data-holiday-toggle=""
          onClick={() => setHolidayMode(!on)}
          className="pointer-events-auto -ml-[7px] text-foreground hover:bg-background/80 dark:hover:bg-background/80 dark:[&_svg]:drop-shadow-[0_0_2px_rgb(0_0_0/0.55)]"
        >
          <Snowflake />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="right">{say}</TooltipContent>
    </Tooltip>
  );
}
