import { ExternalLink } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { ServerStatus } from "@/types/events";

/// The pieces every Settings page is built from (the "Settings redesign"
/// frames in Paper): a heading over a filled card, rows split in the card's
/// own tone, chips, and notes under the page. One place, so a page cannot
/// drift a pixel from the next.

/// A heading and what sits under it. `action` sits at the heading's far end:
/// a harness's switch, a theme's keys.
export function SettingsSection({
  icon,
  title,
  action,
  dim = false,
  children,
  className,
}: {
  icon?: ReactNode;
  title: ReactNode;
  action?: ReactNode;
  /// The heading of something switched off.
  dim?: boolean;
  children?: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("flex flex-col gap-1", className)}>
      <h2
        className={cn(
          "flex h-8 items-center gap-2 px-1 text-ui font-medium text-muted-foreground [&>svg]:size-3.5 [&>svg]:shrink-0",
          dim && "text-muted-foreground/60",
        )}
      >
        {icon}
        <span className="min-w-0 flex-1 truncate">{title}</span>
        {action}
      </h2>
      {children}
    </section>
  );
}

/// The filled card, no border, its rows split by the page's own tone.
export function SettingsCard({ children, className }: { children: ReactNode; className?: string }) {
  // Fallbacks at the use site, not a root default: `--card` is redefined on
  // `body` under transparency, which a root-level alias would never see.
  return (
    <div
      className={cn(
        "flex flex-col divide-y divide-[var(--settings-card-divide,var(--background))] rounded-xl bg-[var(--settings-card,var(--card))]",
        className,
      )}
    >
      {children}
    </div>
  );
}

/// One row of a card: a tile, a title with a line under it, and what the row
/// does at its end. Lines that need the row's width go in `below`.
export function CardRow({
  icon,
  title,
  detail,
  dim = false,
  children,
  below,
  className,
  inert,
}: {
  /// Kept laid out but out of reach, under a field drawn over it.
  inert?: boolean;
  icon?: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  /// Off, or not there: the title steps back.
  dim?: boolean;
  /// The row's controls, at its end.
  children?: ReactNode;
  /// Drawn under the row, indented to the title. A child may draw nothing,
  /// which `empty:` hides.
  below?: ReactNode;
  className?: string;
}) {
  return (
    // Opacity, not `invisible`, for a hidden row: visibility is inherited, and
    // `Button`'s `transition-all` animates it, so buttons lingered a beat.
    <div className={cn("flex flex-col gap-2 p-2", className)} inert={inert}>
      {/* A long question in the row's end takes a line of its own where it would
          otherwise leave the title no room. */}
      <div className="group/row flex min-h-8 items-center gap-3 has-data-question:flex-wrap">
        {icon}
        <div className={cn("flex min-w-0 flex-1 flex-col gap-0.5 group-has-data-question/row:min-w-28", !icon && "pl-1")}>
          <span className={cn("truncate text-ui font-medium", dim && "text-muted-foreground")}>{title}</span>
          {detail && <div className="flex flex-col items-start gap-1 text-xs text-muted-foreground">{detail}</div>}
        </div>
        {children && <div className="ml-auto flex max-w-full shrink-0 items-center gap-2">{children}</div>}
      </div>
      {below && <div className={cn("flex flex-col gap-2 text-xs text-muted-foreground empty:hidden", icon ? "pl-11" : "pl-1")}>{below}</div>}
    </div>
  );
}

/// A row's icon on its tile, with a connection's dot on its corner where it
/// has one.
export function IconTile({
  children,
  status,
  dim = false,
}: {
  children: ReactNode;
  status?: ServerStatus | null;
  dim?: boolean;
}) {
  return (
    <span
      className={cn(
        "relative flex size-8 shrink-0 items-center justify-center rounded-lg bg-(--veil-raised) [&>svg]:size-4",
        dim ? "text-muted-foreground/60" : "text-foreground",
      )}
    >
      {children}
      {status && (
        <span
          aria-hidden
          className={cn(
            "absolute -right-0.5 -bottom-0.5 size-2 rounded-full ring-2 ring-card",
            status === "connected" && "bg-accent-add",
            status === "connecting" && "bg-accent-command",
            status === "disconnected" && "bg-destructive",
          )}
        />
      )}
    </span>
  );
}

/// A row that is a way out of the app: the whole row opens its page, and the
/// mark at its end says it leaves.
export function LinkRow({
  icon,
  title,
  detail,
  onOpen,
}: {
  icon: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  onOpen: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex min-h-12 w-full cursor-pointer items-center gap-3 p-2 text-left outline-none first:rounded-t-xl last:rounded-b-xl hover:bg-(--veil-raised) focus-visible:ring-3 focus-visible:ring-ring/50"
    >
      {icon}
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-ui font-medium">{title}</span>
        {detail && <span className="truncate text-xs text-muted-foreground">{detail}</span>}
      </span>
      <ExternalLink aria-hidden className="mr-1 size-3.5 shrink-0 text-muted-foreground" />
    </button>
  );
}

/// A chip that is a switch: green while on, an outline while off, its label
/// alone either way.
export function ToggleChip({
  on,
  icon,
  label,
  onPress,
  tip,
}: {
  on: boolean;
  icon: ReactNode;
  label: string;
  onPress: () => void;
  tip?: string;
}) {
  const chip = (
    <Button
      variant={on ? "ghost" : "outline"}
      size="sm"
      aria-pressed={on}
      onClick={onPress}
      className={cn("pl-2", toggleTone(on))}
    >
      {icon}
      {label}
    </Button>
  );
  if (!tip) return chip;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{chip}</TooltipTrigger>
      <TooltipContent>{tip}</TooltipContent>
    </Tooltip>
  );
}

function toggleTone(on: boolean): string {
  return on
    ? "bg-accent-add/15 text-accent-add hover:bg-accent-add/25 hover:text-accent-add dark:hover:bg-accent-add/25"
    : "text-muted-foreground [&_svg]:text-muted-foreground";
}

/// A ToggleChip with its icon alone, for a row with no room for the label:
/// the tooltip says what it does.
export function IconToggle({
  on,
  icon,
  tip,
  onPress,
  disabled = false,
  size = "icon",
}: {
  on: boolean;
  icon: ReactNode;
  tip: string;
  onPress: () => void;
  disabled?: boolean;
  size?: "icon" | "icon-sm";
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant={on ? "ghost" : "outline"}
          size={size}
          aria-pressed={on}
          aria-label={tip}
          disabled={disabled}
          onClick={onPress}
          className={cn("shrink-0 rounded-lg", toggleTone(on))}
        >
          {icon}
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">{tip}</TooltipContent>
    </Tooltip>
  );
}

/// The lines under a page: what is worth knowing about all of it. Left, on
/// the card's own edge, so they read as the page's last lines rather than a
/// caption floating under it (Yogesh's call after the first build).
export function Notes({ children }: { children: ReactNode }) {
  return <div className="flex flex-col items-start gap-2 px-1 pt-1 text-xs text-muted-foreground">{children}</div>;
}

export function Note({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
  return (
    <p className="flex items-center gap-2 [&>svg]:size-3 [&>svg]:shrink-0">
      {icon}
      <span>{children}</span>
    </p>
  );
}
