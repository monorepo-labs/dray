import { BLUE, Face, Heart, Picture, TINT } from "../_whats-new-feed/parts";

export const frame = { id: "m7q2n", title: "C All in one place", width: 2560, height: 1440 };

const BOTS = [
  ["round", "cloud", "ghost"],
  ["triangle", "boxy", "brain"],
  ["clover", "capsule", "hexagon"],
] as const;

// Every bot turned to one place: the Feed's own icon, a post with a heart.
export default function Frame() {
  return (
    <Picture>
      <div className="flex h-full justify-between">
        <div className="flex w-[236px] flex-col justify-between">
          {BOTS.map((row, y) => (
            <div key={y} className="flex justify-between">
              {row.map((shape) => (
                <Face key={shape} shape={shape} size={72} fill={TINT} eyes={BLUE} look={[11, (1 - y) * 7]} />
              ))}
            </div>
          ))}
        </div>
        <div className="relative w-[236px]">
          <svg viewBox="0 0 236 262.5" className="absolute inset-0 size-full">
            <path fill={BLUE} d="M0 0H236V216H84L38 262.5V216H0Z" />
          </svg>
          <div className="absolute inset-x-0 top-0 flex h-[216px] items-center justify-center">
            <Heart size={128} fill="#FFFFFF" />
          </div>
        </div>
      </div>
    </Picture>
  );
}
