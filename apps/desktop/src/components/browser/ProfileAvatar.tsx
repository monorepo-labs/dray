import Avatar from "boring-avatars";
import { UserRound } from "lucide-react";

import { OWN_PROFILE } from "@/lib/browser";
import { cn } from "@/lib/utils";

/// Five of the bot faces' colours (`COLOURS` in botAvatar.ts), the ones that
/// read on both light and dark, so a profile sits in the same family.
const PALETTE = ["#3e82f4", "#895df3", "#55b5a4", "#e9993a", "#e74897"];

/// A browser profile's face: a marble seeded by its id, which is minted when
/// the profile is made and outlives a rename, so each profile keeps its own.
/// A task's fresh profile of its own (`OWN_PROFILE`) has no face and draws
/// the plain user icon.
export default function ProfileAvatar({
  id,
  size = 16,
  className,
}: {
  id: string;
  size?: number;
  className?: string;
}) {
  if (id === OWN_PROFILE) {
    return <UserRound aria-hidden className={cn("shrink-0", className)} style={{ width: size, height: size }} />;
  }
  return (
    <Avatar
      aria-hidden
      name={id}
      variant="marble"
      colors={PALETTE}
      size={size}
      className={cn("shrink-0", className)}
    />
  );
}
