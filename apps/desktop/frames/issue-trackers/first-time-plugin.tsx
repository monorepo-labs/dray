import { TRACKERS } from "../_issue-trackers/data";
import { FirstTime } from "../_issue-trackers/first";

export const frame = { id: "cqMHP", title: "1 First time / Jira picked, before its plugin runs", width: 1280, height: 800 };

export default function JiraPicked() {
  return <FirstTime connecting={TRACKERS.jira} />;
}
