import { LAUNCH, MIGRATE, NUMBERS, PRICING, REMINDERS, SIGNIN } from "../_feed2/data";
import Board from "../_feed6/board";

export const frame = { id: "Ac4Ym", title: "A4 After you act", width: 1928, of: "frame:feed/acted" };

const REPLIED = { ...NUMBERS, id: "numbers-replied" };
const OWN = { ...PRICING, id: "pricing-own" };
const SKIPPED = { ...PRICING, id: "pricing-skipped" };
const AGREED = { ...PRICING, id: "pricing-liked" };
const ASKED = { ...MIGRATE, id: "migrate-asked" };

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "Liked", post: NUMBERS },
          { caption: "Replied", post: REPLIED },
          { caption: "Liked and replied, with a picture", post: LAUNCH },
        ],
        [
          { caption: "Answered", post: PRICING },
          { caption: "Answered with several", post: REMINDERS },
          { caption: "Answered in your own words", post: OWN },
          { caption: "Answered, then liked", post: AGREED },
          { caption: "Skipped", post: SKIPPED },
        ],
        [
          { caption: "Allowed", post: MIGRATE },
          { caption: "Denied", post: SIGNIN },
          { caption: "Replied, then allowed", post: ASKED },
        ],
      ]}
      start={{
        [NUMBERS.id]: { liked: true },
        [REPLIED.id]: { said: ["Which customers grew most?"] },
        [LAUNCH.id]: { liked: true, said: ["Great. Make the headline shorter."] },
        [PRICING.id]: { answer: "Annual" },
        [REMINDERS.id]: { answer: "Under $50, Paid by bank transfer" },
        [OWN.id]: { answer: "Whichever they picked last time" },
        [AGREED.id]: { answer: "Annual", liked: true },
        [SKIPPED.id]: { answer: "Skipped" },
        [MIGRATE.id]: { answer: "Allow once" },
        [SIGNIN.id]: { answer: "Deny" },
        [ASKED.id]: { said: ["Is this the staging database?"], answer: "Allow once" },
      }}
    />
  );
}
