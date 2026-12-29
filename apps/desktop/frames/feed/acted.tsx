import Board from "../_feed/board";
import { LAUNCH, NUMBERS, PRICING, SIGNIN } from "../_feed/data";

export const frame = { id: "whagr", title: "The minute after you act", width: 1268, after: "k9Nhc" };

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "Answered", post: PRICING },
          { caption: "Allowed", post: SIGNIN },
          { caption: "Liked", post: NUMBERS },
        ],
        [{ caption: "Liked and replied to", post: LAUNCH }],
      ]}
      start={{
        pricing: { said: ["Annual"], left: 54 },
        "signin-test": { said: ["Allow once"], left: 41 },
        numbers: { liked: true, left: 23 },
        launch: { liked: true, said: ["Great. Say twelve invoices become one in the headline."], left: 50 },
      }}
    />
  );
}
