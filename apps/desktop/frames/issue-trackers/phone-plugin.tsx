import { TRACKERS } from "../_issue-trackers/data";
import { PhoneAddSheet, PhonePick } from "../_issue-trackers/phone";

export const frame = { id: "aCNYD", title: "6 Phone / Jira picked, before its plugin runs", width: 402, height: 874 };

export default function PluginOnPhone() {
  return <PhonePick over={<PhoneAddSheet tracker={TRACKERS.jira} />} />;
}
