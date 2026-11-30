import type { ReactNode } from "react";

import { IconTile } from "@/components/settings/SettingsCard";
import { cn } from "@/lib/utils";

/// One row of a Settings card: the icon on its tile, the label with a line
/// under it, and the control at the far end, centred on the pair.
///
/// `description` is the line under the label, and since the redesign it is
/// for state, not explanation: a version, an account, and above all the
/// reason a control has gone *disabled*, which has nowhere else to be said.
/// What a setting is for goes in the page's notes under the card.
///
/// `stacked` puts the control *under* the label at full width instead, for a
/// control too wide to share a line: pictures to pick between.
///
/// `asGroup` is for a control that is several elements rather than one input:
/// `htmlFor` only reaches a labelable element, so a radio group has to be pointed the
/// other way and name the label by id instead.
export default function SettingRow({
  id,
  icon,
  label,
  description,
  asGroup = false,
  stacked = false,
  dim = false,
  trailing,
  children,
}: {
  id: string;
  /// The row's filled icon, drawn on its tile.
  icon?: ReactNode;
  label: string;
  /// A node, not a string: a row whose reason is best said with a mark beside
  /// it should not have to reach past this for the privilege.
  description?: ReactNode;
  asGroup?: boolean;
  stacked?: boolean;
  /// Off or unavailable: the label steps back.
  dim?: boolean;
  /// A hint about the control, such as the chord that drives it, just before it.
  trailing?: ReactNode;
  children?: ReactNode;
}) {
  const labelEl = (
    <label
      id={asGroup ? id : undefined}
      htmlFor={asGroup ? undefined : id}
      className={cn("truncate text-ui font-medium", dim && "text-muted-foreground")}
    >
      {label}
    </label>
  );
  const text = (
    <div className={cn("flex min-w-0 flex-1 flex-col gap-0.5", !icon && "pl-1")}>
      {labelEl}
      {description && <p className="text-xs text-muted-foreground">{description}</p>}
    </div>
  );
  const tile = icon && <IconTile dim={dim}>{icon}</IconTile>;

  if (stacked) {
    return (
      <div className="flex flex-col gap-2 p-2">
        <div className="flex min-h-8 items-center gap-3">
          {tile}
          {text}
          {trailing}
        </div>
        {children}
      </div>
    );
  }

  return (
    <div className="flex min-h-12 items-center gap-3 p-2">
      {tile}
      {text}
      {(trailing || children) && (
        <div className="flex shrink-0 items-center gap-3">
          {trailing}
          {children}
        </div>
      )}
    </div>
  );
}
