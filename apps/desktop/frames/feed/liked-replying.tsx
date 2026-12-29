import { CSV, LAUNCH, NUMBERS, PORTAL } from "../_feed/data";
import Timeline from "../_feed/timeline";

export const frame = { id: "k9Nhc", title: "Liked, writing a reply", width: 1440, height: 900, after: "zWhr7" };

export default function Frame() {
  return (
    <Timeline
      posts={[PORTAL, LAUNCH, CSV, NUMBERS]}
      start={{ portal: { liked: true, left: 60, replying: true, draft: "Lovely. Can Pay now be a little less bright at night?" } }}
      still
    />
  );
}
