import { EVEN } from "../_feed6/size";
import Timeline from "../_feed6/timeline";

export const frame = { id: "Em4Pz", title: "A4 Nothing waiting", width: 1440, height: 900, of: "frame:feed/empty" };

export default function Frame() {
  return <Timeline posts={[]} size={EVEN} />;
}
