import { TRACKERS } from "../_issue-trackers/data";
import { TrackerSettings } from "../_issue-trackers/settings";

export const frame = { id: "wDfcS", title: "3 Sign in / Jira, from Settings", width: 1280, height: 800 };

export default function SignInJira() {
  return <TrackerSettings connecting={TRACKERS.jira} start={{ site: "pennant.atlassian.net", email: "maya@pennant.dev" }} />;
}
