import { useEffect, useState } from "react";
import { Check, FolderOpen, Mic, RotateCcw, X } from "lucide-react";

import { Button, buttonVariants } from "@/components/ui/button";
import ShortcutKeys from "@/components/ShortcutKeys";
import { Kbd, KbdGroup } from "@/components/ui/kbd";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { RecorderState } from "@/hooks/useTranscription";
import { cn } from "@/lib/utils";

/// The controls are 28px (`icon-sm`), so every state of this component is too.
///
/// Stated rather than inherited, since transcribing draws a `span` where the
/// other two states draw buttons — without a floor the row would collapse to
/// the height of a line of text the moment the model starts, so the composer
/// jumps and then jumps back a second later.
const ROW_H = "h-7";

/// Seconds since `since`, as m:ss, ticking on its own so the composer around
/// it does not render once a second.
function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, []);
  const secs = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <>
      {Math.floor(secs / 60)}:{String(secs % 60).padStart(2, "0")}
    </>
  );
}

/// Dictation, in whichever of its three shapes applies.
///
/// Idle is one button. Recording is a red light and a timer, a discard, and a
/// stop — the level rides the composer's bottom edge as a beam — because stopping and cancelling mean opposite things about the words
/// just spoken and must never be the same press. Handy can get away with one
/// key for both because it types into whatever window has focus; here the
/// transcript lands in a draft the reader can see, so throwing it away has to
/// be deliberate.
export default function DictateControl({
  state,
  startedAt,
  discardArmed = false,
  savedAudio,
  onStart,
  onStop,
  onCancel,
  onRetry,
  onReveal,
  canAgain,
  onAgain,
}: {
  state: RecorderState;
  /// When recording began, for the timer.
  startedAt: number | null;
  /// A first Esc landed, so discard shows as a red pill naming the second.
  discardArmed?: boolean;
  /// Where a run that could not answer left the audio, or `null` where the last
  /// one landed. Its presence is the whole condition for the retry pair — the
  /// backend only hands a path back when there is a file behind it.
  savedAudio: string | null;
  onStart: () => void;
  onStop: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onReveal: () => void;
  /// This draft's last recording that gave words is still kept.
  canAgain: boolean;
  onAgain: () => void;
}) {
  if (state === "transcribing") {
    return (
      // The stop button again, with the tick swapped for a spinner. Recording's
      // rightmost control is where the press just landed, so keeping the same
      // filled circle in the same place says the app is working on what was
      // asked rather than that the control went away.
      //
      // A `span` carrying the button's own classes, not a disabled `Button`:
      // there is nothing to press, and `disabled` would dim the fill to half
      // for a state that lasts under a second — a flicker, not information.
      //
      // `pointer-events-none` is what takes the hover and press states back off
      // it. Those ride along with the fill, and a shape that lightens under the
      // cursor is promising a click that does nothing.
      <span
        className={cn(
          buttonVariants({ size: "icon-sm" }),
          "pointer-events-none rounded-full",
          ROW_H,
        )}
        role="status"
        aria-label="Transcribing"
        aria-live="polite"
      >
        <Spinner />
      </span>
    );
  }

  if (state === "recording") {
    return (
      <div className={cn("flex items-center gap-1", ROW_H)}>
        <span className="flex items-center gap-1.5 px-1 text-ui text-muted-foreground tabular-nums">
          <span className="size-2 animate-rec-pulse rounded-full bg-destructive" aria-hidden />
          {startedAt != null && <Elapsed since={startedAt} />}
        </span>

        {discardArmed ? (
          // Recording carries on meanwhile; it settles back to the X after 3s.
          <Button
            type="button"
            variant="destructive"
            size="sm"
            onClick={onCancel}
            aria-label="Discard recording"
            className="gap-1.5 rounded-full pr-[3px] pl-2.5 text-ui"
          >
            Discard
            <Kbd className="rounded-full bg-destructive/15 px-1.5 text-destructive">Esc</Kbd>
          </Button>
        ) : (
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                onClick={onCancel}
                aria-label="Discard recording"
                className="rounded-full text-muted-foreground"
              >
                <X strokeWidth={2} />
              </Button>
            </TooltipTrigger>
            <TooltipContent side="top">
              Discard
              {/* Twice: the first press only arms it. */}
              <KbdGroup>
                <Kbd>esc</Kbd>
                <Kbd>esc</Kbd>
              </KbdGroup>
            </TooltipContent>
          </Tooltip>
        )}

        <Tooltip>
          <TooltipTrigger asChild>
            {/* Filled, where cancel is a ghost: of the two, this is the one the
                press was for, and the tick says the words are kept. */}
            <Button
              type="button"
              size="icon-sm"
              onClick={onStop}
              aria-label="Stop and transcribe"
              className="rounded-full"
            >
              <Check strokeWidth={2.5} />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="top">
            Stop and transcribe
            <ShortcutKeys ids={["dictate"]} />
          </TooltipContent>
        </Tooltip>
      </div>
    );
  }

  const mic = (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          onClick={onStart}
          aria-label="Dictate"
          className="rounded-full text-muted-foreground"
        >
          <Mic />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">
        Dictate
        <ShortcutKeys ids={["dictate"]} />
      </TooltipContent>
    </Tooltip>
  );

  // Words landed and their recording is kept until this draft is sent or
  // emptied: ghost, since the words in the draft are the answer the reader
  // most likely keeps.
  if (!savedAudio && canAgain)
    return (
      <div className={cn("flex items-center gap-1", ROW_H)}>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              onClick={onAgain}
              aria-label="Transcribe the last recording again"
              className="rounded-full text-muted-foreground"
            >
              <RotateCcw strokeWidth={2} />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="top">Transcribe again</TooltipContent>
        </Tooltip>
        {mic}
      </div>
    );

  if (!savedAudio) return mic;

  // A run that could not answer left the audio on disk, so the words are still
  // recoverable and the offer to recover them belongs here — beside the control
  // that produced them, not in the error line above, which is shared with git
  // and the CLI and says what happened rather than what can be done about it.
  //
  // The mic keeps its place at the end: talking again is still the primary
  // action, and pressing it is what retires this pair.
  return (
    <div className={cn("flex items-center gap-1", ROW_H)}>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            onClick={onReveal}
            aria-label="Show the recording"
            className="rounded-full text-muted-foreground"
          >
            <FolderOpen strokeWidth={2} />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top">Show the recording</TooltipContent>
      </Tooltip>

      <Tooltip>
        <TooltipTrigger asChild>
          {/* Filled, like the stop it stands in for: of the controls on this
              row it is the one carrying the press the reader already made. */}
          <Button
            type="button"
            size="icon-sm"
            onClick={onRetry}
            aria-label="Transcribe the recording again"
            className="rounded-full"
          >
            <RotateCcw strokeWidth={2.5} />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top">Transcribe again</TooltipContent>
      </Tooltip>

      {mic}
    </div>
  );
}
