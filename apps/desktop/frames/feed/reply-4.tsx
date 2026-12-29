import { MIGRATE, NUMBERS, SIGNIN } from "../_feed2/data";
import Board from "../_feed6/board";

export const frame = { id: "Rp4Wc", title: "A4 Reply, open and sent", width: 1304, of: "frame:feed/liked-replying" };

const work = (id: string) => ({ ...NUMBERS, id });
const prompt = (id: string) => ({ ...MIGRATE, id });

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "At rest", post: work("rest") },
          { caption: "Reply open", post: work("open") },
          { caption: "Writing", post: work("writing") },
          { caption: "Liked, then writing", post: work("liked") },
          { caption: "Sent", post: work("sent") },
        ],
        [
          { caption: "Permission prompt, at rest", post: prompt("prompt-rest") },
          { caption: "Reply open, writing", post: prompt("prompt-open") },
          { caption: "Sent, still waiting for an answer", post: prompt("prompt-sent") },
          { caption: "Denied, then writing", post: SIGNIN },
        ],
      ]}
      start={{
        open: { replying: true },
        writing: { replying: true, draft: "Which customers grew most?" },
        liked: { liked: true, replying: true, draft: "Which customers grew most?" },
        sent: { said: ["Which customers grew most?"] },
        "prompt-open": { replying: true, draft: "Is this the staging database?" },
        "prompt-sent": { said: ["Is this the staging database?"] },
        [SIGNIN.id]: { answer: "Deny", replying: true, draft: "Ten times is enough" },
      }}
    />
  );
}
