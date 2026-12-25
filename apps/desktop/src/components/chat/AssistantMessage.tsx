import { useState } from "react";

import { CutMarkdown, Markdown } from "@/components/chat/Markdown";
import { landedReply } from "@/lib/landedReply";
import { cn } from "@/lib/utils";

/// Code in a reply that streamed here is laid out at once. Streamdown leaves a
/// block at a guessed 200px until its first frame on screen, which moved what
/// is under it, left a reader at the bottom short of it, and kept WebKit from
/// painting a selection put back in it.
export const LAID_OUT = "[&_[data-streamdown=code-block]]:[content-visibility:visible]!";

/// Full-width and unbubbled — assistant output is the page's main content, and
/// wrapping code blocks or tables in a bubble only costs horizontal room.
export default function AssistantMessage({ text, className }: { text: string; className?: string }) {
  // Held for as long as it is drawn, since the kept ones are few.
  const [landed] = useState(() => landedReply(text));
  const streamed = landed?.text === text ? landed : null;
  const classes = cn(streamed && LAID_OUT, className) || undefined;
  if (streamed?.blocks) {
    return (
      <CutMarkdown
        shown={{ blocks: streamed.blocks, joined: false, first: 0, streaming: false }}
        className={classes}
      />
    );
  }
  return (
    // The one surface whose paths name files on this machine, so the one that
    // draws them as something to open.
    <Markdown linkFilePaths className={classes}>
      {text}
    </Markdown>
  );
}
