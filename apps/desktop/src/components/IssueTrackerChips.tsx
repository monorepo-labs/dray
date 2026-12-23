import Segmented from "@/components/Segmented";
import TrackerIcon from "@/components/TrackerIcon";
import { setIssueTracker, type Connected } from "@/lib/issueTracker";
import { trackerName, useTrackerPlugins } from "@/lib/trackerPlugins";

import type { IssueTracker } from "@/types/events";

/// Which tracker the composer's `#` menu reads, as marks: the names would be
/// the widest thing in its header. The Issues page has its own dropdown, and
/// both move the one pick.
///
/// Only connected ones are offered, since a menu inside a sentence being typed
/// has nowhere to connect another.
export default function IssueTrackerChips({
  tracker,
  only,
  className,
}: {
  tracker: IssueTracker;
  only: Connected;
  className?: string;
}) {
  const ids = ["linear", "github", "gitlab", ...useTrackerPlugins().map((p) => p.id)];
  return (
    <Segmented
      value={tracker}
      options={ids
        .filter((id) => only[id])
        .map((id) => ({ value: id, label: trackerName(id), content: <TrackerIcon tracker={id} className="size-3.5" /> }))}
      onPick={setIssueTracker}
      label="Tracker"
      className={className}
    />
  );
}
