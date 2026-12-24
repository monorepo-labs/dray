import { landedBlocks, written, type Drawn, type Reply } from "@/lib/longReply";
import { treeOf } from "@/lib/longTree";

export type Landed = { text: string; blocks: Drawn[] };

/// The last few long replies to finish streaming, newest first. The message
/// that takes a reply's place draws its blocks rather than read them all again.
let landed: Landed[] = [];
const KEPT = 4;

/// Keeps a finished reply that was drawn while it streamed.
export function rememberLanded(reply: Reply) {
  const blocks = landedBlocks(reply);
  if (!blocks) return;
  landed = [{ text: blocks.map((b) => written({ long: b.long, raw: b.text })).join(""), blocks }, ...landed].slice(0, KEPT);
}

/// The reply that streamed as `text`, where one did.
export function landedReply(text: string): Landed | null {
  const found = landed.find((l) => l.text === text);
  return found?.blocks.every((b) => !b.long || treeOf(b, true)) ? found : null;
}
