import { memo, useMemo } from "react";

import AssistantMessage, { LAID_OUT } from "@/components/chat/AssistantMessage";
import { CutMarkdown } from "@/components/chat/Markdown";
import { hasText } from "@/lib/botTranscript";
import { drawnBlocks, plainBlocks, written, type Reply, type Seg } from "@/lib/longReply";
import { treeOf } from "@/lib/longTree";

/// Spaces blocks drawn in roots of their own as the landed message's one root
/// does, or all below a heading moves as the reply lands. A root takes its
/// outer margins off; `none` is no margin at all to a browser, so these undo
/// that and leave each block the one it has.
const SPACED = "[&>*:first-child]:mt-[none] [&>*:last-child]:mb-[none] [:where(&>*)]:mb-4";
export const STREAMED = `${SPACED} ${LAID_OUT}`;
/// The reply's own first and last block sit flush, as its message's do.
export const EDGES = "[&>*:first-child>*:first-child]:mt-0 [&>*:last-child>*:last-child]:mb-0";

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
    <div className={EDGES}>
      {Array.from({ length: Math.ceil(settled.length / GROUP) }, (_, g) => (
        <SettledBlocks key={g} blocks={settled} from={g * GROUP} to={Math.min(settled.length, (g + 1) * GROUP)} />
      ))}
      {shown && <CutMarkdown shown={shown} className={STREAMED} />}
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
  return shown ? (
    <CutMarkdown shown={shown} className={STREAMED} />
  ) : (
    <AssistantMessage text={written(seg)} className={STREAMED} />
  );
});
