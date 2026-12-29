import { LAUNCH, MIGRATE, NUMBERS, PRICING, SIGNIN } from "../_feed2/data";
import { Board } from "../_feed2/timeline";

export const frame = { id: "w8FQ5", title: "A2 After you act", width: 1368, of: "frame:feed/acted" };

const ASKED = "Is this the staging database?";
const SECOND = { ...MIGRATE, id: "migrate-replied" };
const OWN = { ...PRICING, id: "pricing-writing" };
const OWNED = { ...PRICING, id: "pricing-own" };
const THIRD = { ...MIGRATE, id: "migrate-allowed" };

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "Writing before deciding", post: MIGRATE },
          { caption: "Replied, still open", post: SECOND },
          { caption: "Then allowed", post: THIRD },
          { caption: "Writing an answer of your own", post: OWN },
          { caption: "Answered with it", post: OWNED },
        ],
        [
          { caption: "Answered", post: PRICING },
          { caption: "Denied, and saying why", post: SIGNIN },
          { caption: "Liked", post: NUMBERS },
          { caption: "Liked and replied to", post: LAUNCH },
        ],
      ]}
      start={{
        [MIGRATE.id]: { replying: true, draft: ASKED },
        [SECOND.id]: { said: [ASKED] },
        [THIRD.id]: { said: [ASKED], answer: "Allow once" },
        [OWN.id]: { other: "Whichever they picked last time" },
        [OWNED.id]: { answer: "Whichever they picked last time" },
        [PRICING.id]: { answer: "Annual" },
        [SIGNIN.id]: { answer: "Deny", replying: true, draft: "Ten times is enough" },
        [NUMBERS.id]: { liked: true },
        [LAUNCH.id]: { liked: true, said: ["Great. Make the headline shorter."] },
      }}
    />
  );
}
