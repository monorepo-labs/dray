import { BLUE, Face, Heart, Picture } from "../_whats-new-feed/parts";

export const frame = { id: "S5eFy", title: "C2 All in one bubble", width: 2560, height: 1440, of: "whats-new-feed/one-place" };

const BOTS = ["round", "cloud", "triangle", "boxy", "ghost", "brain", "clover", "capsule", "hexagon"] as const;

// Every bot in one speech bubble, and the like that answers them.
export default function Frame() {
  return (
    <Picture>
      <svg viewBox="0 0 504 262.5" className="absolute inset-0 size-full">
        <path fill={BLUE} d="M0 0H504V220H92L48 262.5V220H0Z" />
      </svg>
      <div className="absolute inset-x-0 top-0 grid h-[220px] grid-cols-5 place-items-center gap-y-0 px-5 py-4">
        {BOTS.map((shape) => (
          <Face key={shape} shape={shape} size={78} fill="#FFFFFF" eyes={BLUE} />
        ))}
        <Heart size={74} fill="#FFFFFF" />
      </div>
    </Picture>
  );
}
