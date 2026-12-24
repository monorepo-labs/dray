import { Check, Copy } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";

import { Button } from "@/components/ui/button";
import { useCopied } from "@/hooks/useCopied";
import type { AgentAvailability } from "@/types/events";

/// Why the composer will not send, and the two things that fix it.
///
/// Drawn where the composer's error already draws — above the toolbar, so the
/// reason reads before the controls it disables. It is not the error slot
/// itself because this is not a failure that happened: nothing was attempted,
/// and nothing will be until the reader acts on it.
///
/// **No fill.** A well or a tint reads as a result — something that landed —
/// where this is a state the composer is in. `border-border/60` with nothing
/// behind it is the frame [CodeView]/[DiffView] already use for exactly that:
/// a boundary with no claim about what's inside it.
///
/// **`rounded-xl`, one step under the composer card's own `rounded-2xl`.**
/// Matching it exactly read as the same shape repeated; a step down keeps the
/// family without the notice competing with the card it sits above.
///
/// **The command itself is not shown.** The button already carries it —
/// printing it too is the same fact twice, and it was the one line here
/// forcing the row onto two.
///
/// **Buttons sit right, text left**, one row: the two actions are the reply to
/// the sentence beside them, not a block under it.
///
/// **The command is copied, never run.** Each vendor's own install script, not
/// npm: it needs nothing already on the machine, and it's the same route their
/// own docs point at. The link sits beside the button rather than behind it for
/// the reader without `curl`, or wary of piping one into a shell.
///
/// **The sentence is Rust's, and so is whether there are buttons at all.** An
/// agent can be unavailable for a reason installing does not fix — a harness
/// this build cannot drive yet — and offering an installer there sends the
/// reader to fix something that is not broken. So a missing `docsUrl` draws
/// the sentence alone rather than a disabled pair, and a missing
/// `installCommand` beside one (fx on Windows, which has no installer) draws
/// the guide alone.
export default function AgentMissingNotice({ agent }: { agent: AgentAvailability }) {
  const [copied, copy] = useCopied();

  return (
    <div className="mb-2 flex items-center gap-3 rounded-xl border border-border/60 px-3 py-2">
      <p className="min-w-0 flex-1 truncate text-ui text-foreground">{agent.reason}</p>

      {agent.docsUrl && (
        <div className="flex shrink-0 items-center gap-1.5">
          {agent.installCommand && (
            <Button type="button" variant="secondary" size="sm" onClick={() => void copy(agent.installCommand!)}>
              {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
              {copied ? "Copied" : "Copy command"}
            </Button>
          )}
          <Button type="button" variant="ghost" size="sm" onClick={() => void openUrl(agent.docsUrl!)}>
            Install guide
          </Button>
        </div>
      )}
    </div>
  );
}
