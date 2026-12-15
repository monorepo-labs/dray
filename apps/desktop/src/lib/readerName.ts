import type { DrayUser, TrackerAccount } from "@/types/events";

/// What onboarding's bot calls the reader: the first name on their Dray
/// account, and only where they skipped signing in, the one on their GitHub
/// profile. A GitHub profile with no name set answers its login, which nobody
/// goes by unasked, so that reads as none.
export function readerName(account: DrayUser | null, github: Pick<TrackerAccount, "userId" | "userName"> | null): string | null {
  if (account) return firstWord(account.name.split("@")[0]) ?? account.username ?? null;
  if (!github || github.userName.trim().toLowerCase() === github.userId.toLowerCase()) return null;
  return firstWord(github.userName);
}

function firstWord(name: string): string | null {
  return name.trim().split(/\s+/)[0] || null;
}
