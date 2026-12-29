import { PRICING, REMINDERS } from "../_feed2/data";
import { Board } from "../_feed3/timeline";

export const frame = { id: "mnZ7z", title: "A3 Questions", width: 1304, of: "frame:feed/timeline" };

const OWN = { ...PRICING, id: "pricing-own" };
const PICKED = { ...REMINDERS, id: "reminders-picked" };

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "One answer: a click sends it", post: PRICING },
          { caption: "One answer, in your own words", post: OWN },
        ],
        [
          { caption: "Several answers", post: REMINDERS },
          { caption: "Several, picked", post: PICKED },
        ],
      ]}
      begun={{
        [OWN.id]: { text: "Whichever they picked last time" },
        [PICKED.id]: { picked: ["Under $50", "Paid by bank transfer"], text: "Anyone on a trial" },
      }}
    />
  );
}
