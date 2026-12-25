import { landedBlocks, written, type Drawn, type Reply } from "@/lib/longReply";
import { treeOf } from "@/lib/longTree";

/// `blocks` where the message can draw the streamed ones, null for a short reply
/// or one that would read differently.
export type Landed = { text: string; blocks: Drawn[] | null };

/// The last few replies to finish streaming, newest first. The message that
/// takes a long one's place draws its blocks rather than read them all again.
let landed: Landed[] = [];
const KEPT = 4;

/// Keeps a finished reply that was drawn while it streamed.
export function rememberLanded(reply: Reply) {
  const blocks = landedBlocks(reply);
  const text = [...reply.settled, ...reply.closed, { long: reply.long, raw: reply.live }].map(written).join("");
  landed = [{ text, blocks }, ...landed].slice(0, KEPT);
}

/// The reply that streamed as `text`, where one did.
export function landedReply(text: string): Landed | null {
  const found = landed.find((l) => l.text === text);
  return found?.blocks?.some((b) => b.long && !treeOf(b, true)) ? { text, blocks: null } : (found ?? null);
}
