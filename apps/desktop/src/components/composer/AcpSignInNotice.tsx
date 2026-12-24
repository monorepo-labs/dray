import { useState } from "react";
import { KeyRound, LogIn, SquareTerminal, TriangleAlert } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { newTerminal, openTerminal } from "@/lib/terminal";
import { invoke, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { AcpSignIn, AgentAvailability } from "@/types/events";

/// An added agent that needs signing in, and its own way in, run on the
/// machine it runs on: a terminal method in a terminal tab there, an agent
/// method by asking the agent. [LoginExpiredNotice]'s frame and rules: send
/// stays blocked until the reader acts, and acting is what clears it.
export default function AcpSignInNotice({
  agent,
  server,
  row,
  home,
  onHandled,
}: {
  agent: AgentAvailability;
  server: ServerId;
  /// The terminal's row: the session, or the new-task page's.
  row: string;
  /// Whether the row's terminal is a home one, as the new-task page's are.
  home: boolean;
  onHandled: () => void;
}) {
  const methods = agent.acp?.signIn ?? [];
  const method = methods.find((m) => m.kind === "terminal") ?? methods[0];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const id = agent.harness.slice("acp:".length);

  const signIn = async () => {
    if (!method) return;
    setBusy(true);
    setError(null);
    try {
      const tab = method.kind === "terminal" ? newTerminal(row, server, home) : null;
      await invoke<AcpSignIn>(
        "acp_agent_sign_in",
        { id, method: method.id, row: tab ? row : null, home, n: tab?.n ?? null },
        server,
      );
      if (tab) openTerminal(row, tab);
      onHandled();
    } catch (e) {
      setError(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mb-2 flex items-center gap-3 rounded-xl border border-border/60 px-3 py-2">
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <KeyRound className="size-3.5 shrink-0 text-muted-foreground" />
        <p className="truncate text-ui text-foreground">{agent.label} isn&rsquo;t signed in</p>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        {!method ? (
          <Button type="button" variant="ghost" size="sm" onClick={onHandled}>
            Dismiss
          </Button>
        ) : (
          <Tooltip key={error ? "failed" : "idle"} open={error ? true : undefined}>
            <TooltipTrigger asChild>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={busy}
                className={cn(error && "text-destructive")}
                onClick={() => void signIn()}
              >
                {error ? (
                  <TriangleAlert className="size-3.5" />
                ) : method.kind === "terminal" ? (
                  <SquareTerminal className="size-3.5" />
                ) : (
                  <LogIn className="size-3.5" />
                )}
                Sign in
              </Button>
            </TooltipTrigger>
            <TooltipContent side="bottom" className={cn(error && "max-w-xs text-wrap")}>
              {error ?? method.name}
            </TooltipContent>
          </Tooltip>
        )}
      </div>
    </div>
  );
}
