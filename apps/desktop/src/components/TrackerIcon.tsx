import GitHubIcon from "@/components/GitHubIcon";
import GitLabIcon from "@/components/GitLabIcon";
import LinearIcon from "@/components/LinearIcon";
import { trackerName, useTrackerPlugins } from "@/lib/trackerPlugins";
import { cn } from "@/lib/utils";
import type { IssueTracker } from "@/types/events";

/// A tracker's mark: the built-in ones' own glyphs, a plugin's from its folder,
/// and its first letter where it ships none or is no longer installed.
export default function TrackerIcon({ tracker, className }: { tracker: IssueTracker; className?: string }) {
  const plugins = useTrackerPlugins();
  if (tracker === "linear") return <LinearIcon className={className} />;
  if (tracker === "github") return <GitHubIcon className={className} />;
  if (tracker === "gitlab") return <GitLabIcon className={className} />;
  const icon = plugins.find((p) => p.id === tracker)?.icon;
  if (icon) return <img src={icon} alt="" className={cn("size-4 shrink-0 object-contain", className)} />;
  return (
    <span aria-hidden className={cn("flex size-4 shrink-0 items-center justify-center text-xs font-medium", className)}>
      {trackerName(tracker).charAt(0).toUpperCase()}
    </span>
  );
}
