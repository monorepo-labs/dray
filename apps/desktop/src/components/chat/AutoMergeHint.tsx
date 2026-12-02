import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { autoMergeHintHidden, hideAutoMergeHint } from "@/lib/autoMergeHint";
import { setAutoMerge } from "@/lib/bots";
import { cn } from "@/lib/utils";
import type { Bot } from "@/types/events";

/// Under the bot's message saying a task's work is ready (`approvalReply`):
/// the bot's Auto merge switch and what it is for, until the reader turns it
/// on once or picks Don't show again. Read at mount, so the message it was
/// turned on under keeps it and later ones do not. Absent where the bot's
/// agent takes no such permission (`autoMerge` undefined).
export default function AutoMergeHint({ bot }: { bot: Bot }) {
  const [hidden, setHidden] = useState(autoMergeHintHidden);
  // Turned on here, so this strip stays to show it took.
  const [here, setHere] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const on = bot.autoMerge === true;
  useEffect(() => {
    if (on) hideAutoMergeHint();
  }, [on]);
  if (bot.autoMerge === undefined || hidden || (on && !here)) return null;
  const id = `auto-merge-hint-${bot.id}`;
  const toggle = (next: boolean) => {
    setError(null);
    if (next) {
      hideAutoMergeHint();
      setHere(true);
    }
    setAutoMerge(bot, next).catch((e) => setError(String(e)));
  };
  return (
    <div className="-mt-2 flex w-full max-w-lg items-center gap-2 self-start px-1 text-ui text-muted-foreground">
      <Switch id={id} checked={on} onCheckedChange={toggle} />
      <label
        htmlFor={id}
        className={cn("min-w-0 flex-1 cursor-pointer truncate", error && "text-destructive")}
        title={error ?? undefined}
      >
        {error
          ? "Couldn't change Auto merge"
          : on
            ? "On. 👍 finished work and your bot takes it from there"
            : "Let your bot merge work you've approved"}
      </label>
      {!here && (
        <Button
          variant="ghost"
          size="xs"
          className="text-muted-foreground"
          onClick={() => {
            hideAutoMergeHint();
            setHidden(true);
          }}
        >
          Don't show again
        </Button>
      )}
    </div>
  );
}
