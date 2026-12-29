import type { Question } from "@/types/events";

import { PRICING, REMINDERS } from "../_feed2/data";
import Board from "../_feed6/board";

export const frame = { id: "Qs4Rt", title: "A4 Questions", width: 1304, of: "frame:feed/timeline" };

const OWN = { ...PRICING, id: "pricing-own" };
const PICKED = { ...REMINDERS, id: "reminders-picked" };
const LONG = {
  ...REMINDERS,
  id: "refunds",
  task: "Refunds for yearly plans",
  age: "9m",
  questions: [
    {
      question: "What happens when someone cancels a yearly plan halfway?",
      header: "Refunds",
      multiSelect: false,
      freeText: true,
      options: [
        { label: "Refund the months left", description: "Money goes back to the card they paid with, less the two free months", preview: null },
        { label: "Keep it running", description: "They stay on the plan until the year ends", preview: null },
      ],
    } as Question,
  ],
};

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "One answer: a click sends it", post: PRICING },
          { caption: "One answer, in your own words", post: OWN },
          { caption: "One answer, long options wrap", post: LONG },
        ],
        [
          { caption: "Several answers, none picked", post: REMINDERS },
          { caption: "Several answers, picked and typed", post: PICKED },
        ],
      ]}
      begun={{
        [OWN.id]: { text: "Whichever they picked last time" },
        [PICKED.id]: { picked: ["Under $50", "Paid by bank transfer"], text: "Anyone on a trial" },
      }}
    />
  );
}
