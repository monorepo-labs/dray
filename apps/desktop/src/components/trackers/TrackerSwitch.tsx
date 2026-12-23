import { ChevronDown, Plus } from "lucide-react";

import TrackerIcon from "@/components/TrackerIcon";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { accountLine, setIssueTracker, type OnIssues } from "@/lib/issueTracker";
import { useRefusedTrackers } from "@/lib/refusedTrackers";
import { trackerName } from "@/lib/trackerPlugins";
import type { IssueTracker } from "@/types/events";

/// The page's name is the tracker on it, and the way to another. It lists only
/// what is on Issues, so it reads the same with one tracker or ten.
export default function TrackerSwitch({ rows, value, onAdd }: { rows: OnIssues[]; value: IssueTracker; onAdd: () => void }) {
  const refused = useRefusedTrackers();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" className="-ml-1 px-2 text-sm" aria-label={`Tracker: ${trackerName(value)}`}>
          <TrackerIcon tracker={value} />
          {trackerName(value)}
          <ChevronDown className="size-3.5 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-72">
        {rows.map(({ id, account, reading }) => (
          <DropdownMenuCheckboxItem key={id} checked={id === value} onCheckedChange={() => setIssueTracker(id)} className="gap-2.5 py-1.5">
            <TrackerIcon tracker={id} />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="truncate text-ui">{trackerName(id)}</span>
              {(!account && !reading) || refused.has(id) ? (
                <span className="text-xs text-destructive">Signed out. Connect it again</span>
              ) : (
                account && <span className="truncate text-xs text-muted-foreground">{accountLine(account)}</span>
              )}
            </span>
          </DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuItem className="gap-2.5 py-2 text-ui" onSelect={onAdd}>
          <Plus />
          Add a tracker
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
