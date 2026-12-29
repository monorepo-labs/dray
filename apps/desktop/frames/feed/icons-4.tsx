import type { ComponentType } from "react";
import { BookOpenIcon, ChatBubbleBottomCenterTextIcon, EyeIcon, InboxIcon, NewspaperIcon } from "@heroicons/react/16/solid";

import { TooltipProvider } from "@/components/ui/tooltip";

import { MIGRATE, NUMBERS } from "../_feed2/data";
import { useFeed } from "../_feed2/feed";
import { Glyphs, ReplyFilled } from "../_feed6/glyphs";
import SizedPost, { Actions } from "../_feed6/post";
import { EVEN } from "../_feed6/size";

export const frame = { id: "Ic4Nz", title: "A4 Icons for Reply and Mark as read", width: 1304, of: "frame:feed/timeline" };

type Glyph = ComponentType<{ className?: string }>;
const READ: [string, Glyph][] = [
  ["Eye", EyeIcon],
  ["Open book", BookOpenIcon],
  ["Tray", InboxIcon],
  ["Newspaper", NewspaperIcon],
];
const row = (i: number) => ({ ...NUMBERS, id: `row-${i}` });

function Column({ caption, Reply }: { caption: string; Reply: Glyph }) {
  const feed = useFeed([...READ.map((_, i) => row(i)), MIGRATE], {}, true);
  return (
    <section className="flex w-[600px] shrink-0 flex-col gap-10">
      <h2 className="px-3.5 text-ui text-muted-foreground">{caption}</h2>
      <div className="flex flex-col gap-6">
        {READ.map(([name, Read], i) => (
          <Glyphs key={name} value={{ Reply, Read }}>
            <div className="flex items-center px-3.5">
              <span className="w-40 text-ui text-muted-foreground">{name}</span>
              <Actions post={row(i)} feed={feed} size={EVEN} />
            </div>
          </Glyphs>
        ))}
      </div>
      <Glyphs value={{ Reply, Read: BookOpenIcon }}>
        <SizedPost post={MIGRATE} feed={feed} size={EVEN} />
      </Glyphs>
    </section>
  );
}

export default function Frame() {
  return (
    <TooltipProvider>
      <main className="flex items-start gap-6 bg-background p-10 text-foreground">
        <Column caption="1. Reply as a filled arrow" Reply={ReplyFilled} />
        <Column caption="2. Reply as a filled message" Reply={ChatBubbleBottomCenterTextIcon} />
      </main>
    </TooltipProvider>
  );
}
