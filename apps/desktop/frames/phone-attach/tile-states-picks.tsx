import { CHECKOUT, type Item, SPEC, VIDEO } from "../_phone-attach/items";
import { T, Tile } from "../_phone-attach/parts";

export const frame = { id: "p1Rh7", title: "4 Uploads / A · Every tile, every state", width: 860, height: 380, of: "frame:phone-attach/tile-states", status: "final" };

const STATES: [string, Partial<Item>][] = [
  ["Ready", {}],
  ["Uploading", { state: "uploading", progress: 62 }],
  ["Failed", { state: "failed" }],
  ["Too large", { state: "large", size: 248 }],
];

export default function TileStates() {
  return (
    <div
      className="grid h-[380px] w-[860px] grid-cols-[72px_repeat(4,156px)] content-center items-center justify-center gap-x-6 gap-y-5 bg-background text-foreground"
      style={{ fontFamily: "-apple-system, BlinkMacSystemFont, sans-serif" }}
    >
      <span />
      {STATES.map(([label]) => <span key={label} className={`text-muted-foreground ${T.footnote}`}>{label}</span>)}
      {([["Picture", CHECKOUT], ["Video", VIDEO], ["File", SPEC]] as const).map(([kind, item]) => [
        <span key={kind} className={`text-muted-foreground ${T.footnote}`}>{kind}</span>,
        ...STATES.map(([label, state]) => (
          <span key={kind + label} className="flex"><Tile item={{ ...item, ...state }} small /></span>
        )),
      ])}
    </div>
  );
}
