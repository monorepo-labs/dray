import { BOT_BUBBLE, Merge, Messaged, Sent, Waiting } from "@/components/home/Bots";
import { MachinesCrop } from "@/components/home/Everywhere";
import { AGENTS } from "@/components/home/Subscriptions";
import type { Art } from "@/lib/vs";

/// A "Where Dray is different" card's drawing, each one borrowed from the
/// homepage rather than drawn again, so the two stay one style.
export function DifferenceArt({ art }: { art: Art }) {
  switch (art) {
    case "devices":
    case "machines":
      return <MachinesCrop crop={art} className="w-full max-w-[300px] pb-2" />;
    case "bot":
      return (
        <div className="mx-auto flex w-full max-w-[300px] flex-col gap-3">
          <Sent>Fix the flaky upload test.</Sent>
          <Messaged verb="Started a task" task="Flaky upload test" />
          <p className={`self-start ${BOT_BUBBLE}`}>Done. #1032 is ready to merge.</p>
        </div>
      );
    // Drawn for a half-width homepage tile; `zoom` shrinks the layout box
    // with the drawing, where a transform would leave it full size.
    case "merge":
      return (
        <div style={{ zoom: 0.66 }} className="w-full">
          <Merge />
        </div>
      );
    case "waiting":
      return (
        <div style={{ zoom: 0.85 }} className="w-full">
          <Waiting />
        </div>
      );
    case "agents":
      return (
        <div className="mx-auto grid grid-cols-4 gap-[2px]">
          {AGENTS.map(([name, glyph]) => (
            <div key={name} className="flex size-[72px] items-center justify-center bg-[#FFFFFF14] light:bg-white">
              <div style={{ zoom: 0.7 }}>{glyph}</div>
            </div>
          ))}
        </div>
      );
  }
}
