import { CSV, LAUNCH, NUMBERS } from "../_feed2/data";
import { EVEN } from "../_feed6/size";
import Timeline from "../_feed6/timeline";

export const frame = { id: "Lv4Hb", title: "A4 One leaving", width: 1440, height: 900, of: "frame:feed/leaving" };

const START = { [LAUNCH.id]: { liked: true, leaving: true } };

export default function Frame() {
  return <Timeline posts={[LAUNCH, CSV, NUMBERS]} start={START} size={EVEN} still />;
}
