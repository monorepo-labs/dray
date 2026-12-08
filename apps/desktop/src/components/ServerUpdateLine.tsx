import { useState } from "react";

import { CheckIcon } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { serverName, useServers } from "@/lib/servers";
import { ServerTooOld, updateServer } from "@/lib/serverUpdate";
import { LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";

/// "<Server> needs an update", with Update on a remote server: it updates in
/// place, restarts once idle, and the app reconnects to the new release. This
/// Mac updates with the app, so it gets the line alone.
export function ServerUpdateLine({ server, className }: { server: ServerId; className?: string }) {
  const info = useServers().find((s) => s.id === server);
  // The release it ran when Update was pressed; another one back is done.
  const [from, setFrom] = useState<string | null | undefined>(undefined);
  const [said, setSaid] = useState<string | null>(null);
  const updating = from !== undefined;
  const done = updating && info?.status === "connected" && !info.restarting && info.release !== from;

  const update = () => {
    setSaid(null);
    setFrom(info?.release ?? null);
    updateServer(server).then(
      (answer) => {
        if (answer !== "current") return;
        setFrom(undefined);
        setSaid("No newer release yet");
      },
      (e) => {
        setFrom(undefined);
        setSaid(String(e));
      },
    );
  };

  return (
    <div className={cn("flex flex-col gap-1", className)}>
      <div className="flex min-h-8 items-center gap-2 text-ui">
        <span className="min-w-0 flex-1">{serverName(server)} {done ? "is up to date" : "needs an update"}</span>
        {server !== LOCAL &&
          (done ? (
            <CheckIcon className="size-4 shrink-0 text-accent-add" />
          ) : (
            <Button size="sm" disabled={updating || info?.status !== "connected"} onClick={update}>
              {updating && <Spinner className="size-3.5" />}
              {updating ? "Updating…" : "Update"}
            </Button>
          ))}
      </div>
      {said && <p className="text-xs break-words text-muted-foreground">{said}</p>}
    </div>
  );
}

/// A failed call's line: a server too old for it asks for an update, anything
/// else reads as itself.
export function FailureLine({ error, className }: { error: unknown; className?: string }) {
  if (error === null || error === undefined || error === "") return null;
  if (error instanceof ServerTooOld) return <ServerUpdateLine server={error.server} className={className} />;
  return <p className={cn("text-ui break-words text-destructive", className)}>{String(error)}</p>;
}
