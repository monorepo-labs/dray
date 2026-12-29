import { REPLIED } from "../_feed2/data";
import Timeline from "../_feed2/timeline";

export const frame = { id: "6BkMd", title: "A2 Timeline, reply box from C2", width: 1440, height: 900, of: "frame:feed/timeline" };

// Sent on the first post, being typed on the second, empty on the rest.
const START = { ...REPLIED, portal: { draft: "Looks good. Does it follow the system" } };

export default function Frame() {
  return <Timeline reply="box" start={START} />;
}
