import Board from "../_feed/board";
import { CSV, LAUNCH, NUMBERS, PORTAL, PRICING, REMINDERS, SIGNIN } from "../_feed/data";

export const frame = { id: "zWhr7", title: "Kinds of post", width: 1880, after: "AYbS0" };

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "A question: a click answers it", post: PRICING },
          { caption: "A question with several answers", post: REMINDERS },
          { caption: "A permission prompt, from a task of your own", post: SIGNIN },
        ],
        [
          { caption: "Work done, with a video", post: PORTAL },
          { caption: "Work done, in words", post: NUMBERS },
        ],
        [
          { caption: "Work done, with a picture", post: LAUNCH },
          { caption: "Work to review", post: CSV },
        ],
      ]}
    />
  );
}
