import Avatar from "@/components/Avatar";
import type { TeamMember } from "@/types/events";

/// Where the composer sits under a teammate's task (#1742): whose it is, and
/// that the reader can follow it but not write to it. Sized like the composer's
/// resting height, so switching to and from it moves nothing above.
export default function TeammateTask({ member }: { member: TeamMember }) {
  return (
    <div className="mx-auto w-full max-w-3xl px-4 pb-4">
      <div className="flex h-12 items-center gap-2 rounded-xl border border-border/60 px-3 text-ui text-muted-foreground">
        <Avatar src={member.image ?? null} name={member.name} className="size-5 text-[10px]" />
        <span className="truncate">
          <span className="text-foreground">{member.name}</span>&apos;s task. You can follow it, but only {firstName(member.name)} can send to it.
        </span>
      </div>
    </div>
  );
}

function firstName(name: string): string {
  return name.trim().split(/\s+/)[0] || "they";
}
