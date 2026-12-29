import { REPLIED } from "../_feed2/data";
import Timeline from "../_feed2/timeline";

export const frame = { id: "t7iiu", title: "A2 Timeline, reply always there, every post", width: 1440, height: 2870, of: "frame:feed/timeline" };

// Sent on the first post, being typed on the second, empty on the rest.
const START = { ...REPLIED, portal: { draft: "Looks good. Does it follow the system" } };

export default function Frame() {
  return <Timeline reply="line" start={START} tall="[&>div]:h-[2870px]!" />;
}
