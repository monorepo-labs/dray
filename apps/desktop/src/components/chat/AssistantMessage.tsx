import { useState } from "react";

import { CutMarkdown, Markdown } from "@/components/chat/Markdown";
import { landedReply } from "@/lib/landedReply";

/// Full-width and unbubbled — assistant output is the page's main content, and
/// wrapping code blocks or tables in a bubble only costs horizontal room.
export default function AssistantMessage({ text }: { text: string }) {
  // Held for as long as it is drawn, since the kept ones are few.
  const [landed] = useState(() => landedReply(text));
  if (landed?.text === text) return <CutMarkdown shown={{ blocks: landed.blocks, joined: false, first: 0, streaming: false }} />;
  return (
    // The one surface whose paths name files on this machine, so the one that
    // draws them as something to open.
    <Markdown linkFilePaths>{text}</Markdown>
  );
}
