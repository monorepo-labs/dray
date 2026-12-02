import Avatar from "@/components/Avatar";
import { isMe, isShared, memberOf, useTeam } from "@/lib/team";
import type { ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { TeamMember } from "@/types/events";

/// The teammate `userId` names (`null` the server's owner), or `null` where no
/// face is drawn: a server of one, the reader's own, or a chat only one
/// person has written in (`authors`, as `ChatSessionContext` lists them).
export function useTeammate(
  server: ServerId,
  userId: string | null | undefined,
  authors?: string[],
): TeamMember | null {
  const team = useTeam(server);
  if (!isShared(team) || isMe(team, userId)) return null;
  if (authors && new Set(authors.map((a) => a || team.ownerId || "")).size < 2) return null;
  return memberOf(team, userId);
}

/// A teammate's face beside what they did (#1742), at the end of a task they
/// started; their messages draw theirs through [`useTeammate`]. Draws nothing
/// on a server of one, and nothing for the reader's own, so a team only adds
/// faces where someone else acted.
export default function TeamFace({
  server,
  userId,
  label = false,
  className,
}: {
  server: ServerId;
  /// The member, or `null` for the server's owner.
  userId: string | null | undefined;
  /// Their name beside the face, where there is room for it.
  label?: boolean;
  className?: string;
}) {
  const member = useTeammate(server, userId);
  if (!member) return null;
  const face = <Avatar src={member.image ?? null} name={member.name} className={cn(!label && className)} />;
  if (!label) return <span title={member.name}>{face}</span>;
  return (
    <span className={cn("flex min-w-0 items-center gap-1 text-ui text-muted-foreground", className)}>
      {face}
      <span className="truncate">{member.name}</span>
    </span>
  );
}
