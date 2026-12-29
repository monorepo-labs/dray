import { Face, PALE, Picture } from "../_whats-new-feed/parts";
import { Actions, Name, Night, Says } from "../_whats-new-feed/social";

export const frame = { id: "lMBZM", title: "D Post card, alone", width: 2560, height: 1440, status: "final" };

// One card the size of the picture, its photo running edge to edge.
export default function Frame() {
  return (
    <Picture>
      <article className="flex h-full flex-col" style={{ background: PALE }}>
        <div className="flex items-center gap-3 px-4 pt-3.5 pb-3">
          <Face shape="round" size={58} />
          <div>
            <Name name="Developer" ago="2m" />
            <Says>Dark mode is ready.</Says>
          </div>
        </div>
        <Night width={504} height={125} />
        <div className="flex flex-1 items-center px-4">
          <Actions />
        </div>
      </article>
    </Picture>
  );
}
