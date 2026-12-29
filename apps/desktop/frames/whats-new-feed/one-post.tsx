import { Arrow, Face, HEAD, Heart, Picture, TINT } from "../_whats-new-feed/parts";

export const frame = { id: "xzl3I", title: "A One post", width: 2560, height: 1440 };

// The Feed's own unit, and nothing else: who, what, and the like it just got.
export default function Frame() {
  return (
    <Picture>
      <Face shape="round" size={108} />
      <p className="absolute top-[-12px] left-[126px] text-[80px] leading-[84px] whitespace-nowrap" style={HEAD}>
        Dark mode
        <br />
        is done.
      </p>
      <div className="absolute bottom-0 left-[131px] flex items-end gap-7">
        <Heart size={72} />
        <Arrow size={72} fill={TINT} />
      </div>
    </Picture>
  );
}
