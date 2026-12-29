import { PRICING } from "../_feed2/data";
import InAChat from "../_feed6/card";
import { questionOf } from "../_feed3/timeline";

export const frame = { id: "Cq4Un", title: "A4 Question card in a chat, one answer", width: 1440, height: 900, of: "frame:feed/question-card-one" };

export default function Frame() {
  return (
    <InAChat
      asked="Add yearly billing to the pricing page."
      said="The switch between the two is in, and both sets of prices show. One thing to settle before I finish."
      question={questionOf(PRICING)!}
    />
  );
}
