import { memo, useMemo } from "react";

import AssistantMessage from "@/components/chat/AssistantMessage";
import { CutMarkdown } from "@/components/chat/Markdown";
import { hasText } from "@/lib/botTranscript";
import { drawnBlocks, plainBlocks, written, type Reply, type Seg } from "@/lib/longReply";
import { treeOf } from "@/lib/longTree";

/// A reply still being written.
export default function StreamingReply({ reply }: { reply: Reply }) {
  const { settled } = reply;
  const shown = useMemo(() => {
    if (!reply.long && !reply.closed.length && !hasText(reply.live)) return null;
    const cut = drawnBlocks(reply);
    const shown = cut.blocks.every((b) => !b.long || treeOf(b, false)) ? cut : plainBlocks(reply);
    return { ...shown, first: settled.length, streaming: true };
  }, [reply, settled]);
  return (
    <div className="space-y-4">
      {Array.from({ length: Math.ceil(settled.length / GROUP) }, (_, g) => (
        <SettledBlocks key={g} blocks={settled} from={g * GROUP} to={Math.min(settled.length, (g + 1) * GROUP)} />
      ))}
      {shown && <CutMarkdown shown={shown} />}
    </div>
  );
}

const GROUP = 32;

/// Some of the reply's finished blocks, each drawn once. `settled` only ever
/// grows at its end, so the same range is the same blocks.
const SettledBlocks = memo(
  function SettledBlocks({ blocks, from, to }: { blocks: Seg[]; from: number; to: number }) {
    return blocks.slice(from, to).map((seg, i) => <SettledBlock key={from + i} seg={seg} />);
  },
  (a, b) => a.from === b.from && a.to === b.to,
);

const SettledBlock = memo(function SettledBlock({ seg }: { seg: Seg }) {
  const shown = useMemo(() => {
    if (!seg.long) return null;
    const block = { long: seg.long, text: seg.raw };
    return treeOf(block, true) && { blocks: [block], joined: false, first: 0, streaming: false };
  }, [seg]);
  return shown ? <CutMarkdown shown={shown} /> : <AssistantMessage text={written(seg)} />;
});
