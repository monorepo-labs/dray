import type { ReactNode } from "react";

import { BLUE, Face, HEAD, Heart, INK, PALE, Picture, TINT } from "../_whats-new-feed/parts";

export const frame = { id: "F1ScT", title: "B Every kind, answered there", width: 2560, height: 1440 };

function Post({ shape, says, children }: { shape: "round" | "triangle" | "brain"; says: string; children: ReactNode }) {
  return (
    <div className="flex min-h-0 flex-1 gap-[3px]">
      <div className="flex min-w-0 flex-1 items-center gap-4 pl-4" style={{ background: PALE }}>
        <Face shape={shape} size={54} />
        <p className="text-[38px] leading-none whitespace-nowrap" style={HEAD}>
          {says}
        </p>
      </div>
      <div className="flex w-[141px] shrink-0 gap-[3px]">{children}</div>
    </div>
  );
}

function Tile({ children, fill = BLUE }: { children: ReactNode; fill?: string }) {
  return (
    <div className="flex flex-1 items-center justify-center text-[38px] leading-none" style={{ ...HEAD, background: fill, color: fill === BLUE ? "#FFFFFF" : INK }}>
      {children}
    </div>
  );
}

// The three things that become a post, each with its answer in reach.
export default function Frame() {
  return (
    <Picture>
      <div className="flex h-full flex-col gap-[3px]">
        <Post shape="round" says="Which logo?">
          <Tile>A</Tile>
          <Tile fill={TINT}>B</Tile>
        </Post>
        <Post shape="triangle" says="Run the tests?">
          <Tile>Allow</Tile>
        </Post>
        <Post shape="brain" says="It’s done.">
          <Tile>
            <Heart size={44} fill="#FFFFFF" />
          </Tile>
        </Post>
      </div>
    </Picture>
  );
}
