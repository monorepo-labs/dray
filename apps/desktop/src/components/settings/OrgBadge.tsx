import { badgeOf } from "@/lib/serverOrgs";
import { cn } from "@/lib/utils";
import type { LinkedOrg } from "@/types/events";

/// An org's initial on its colour, or N for no organization: Servers' groups
/// and Cloud's org pickers.
export default function OrgBadge({ org }: { org: LinkedOrg | null }) {
  return (
    <span
      aria-hidden
      className={cn(
        "flex size-4 shrink-0 items-center justify-center rounded-sm text-[10px] leading-3 font-semibold",
        org ? cn(badgeOf(org), "text-white") : "bg-foreground/80 text-background",
      )}
    >
      {(org?.name.trim()[0] ?? "N").toUpperCase()}
    </span>
  );
}
