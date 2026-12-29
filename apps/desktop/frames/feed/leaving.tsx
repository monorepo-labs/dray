import { CSV, LAUNCH, NUMBERS } from "../_feed/data";
import Timeline from "../_feed/timeline";

export const frame = { id: "JZ6FY", title: "One leaving", width: 1440, height: 900, after: "whagr" };

export default function Frame() {
  return <Timeline posts={[LAUNCH, CSV, NUMBERS]} start={{ launch: { liked: true, left: 0, leaving: true } }} still />;
}
