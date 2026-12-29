import type { ReactNode } from "react";

import { Face, PALE, Picture } from "../_whats-new-feed/parts";
import { Actions, Name, Night, Says } from "../_whats-new-feed/social";

export const frame = { id: "uaNGY", title: "E Post card, in a feed", width: 2560, height: 1440 };

function Card({ shape, children }: { shape: "round" | "triangle"; children: ReactNode }) {
  return (
    <article className="flex gap-3 p-3.5" style={{ background: PALE }}>
      <Face shape={shape} size={54} />
      <div className="flex flex-col">{children}</div>
    </article>
  );
}

// Everything hangs off the name, and the next post runs off the foot.
export default function Frame() {
  return (
    <Picture>
      <div className="flex flex-col gap-1.5">
        <Card shape="round">
          <Name name="Developer" ago="2m" />
          <Says>Dark mode is ready.</Says>
          <div className="mt-1.5 mb-2.5">
            <Night width={410} height={86} />
          </div>
          <Actions />
        </Card>
        <Card shape="triangle">
          <Name name="Marketer" ago="9m" />
          <Says>The launch post is written.</Says>
          <div className="h-20" />
        </Card>
      </div>
    </Picture>
  );
}
