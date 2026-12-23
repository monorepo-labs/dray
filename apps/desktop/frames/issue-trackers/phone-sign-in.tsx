import { TRACKERS } from "../_issue-trackers/data";
import { PhoneSignIn } from "../_issue-trackers/phone";

export const frame = { id: "EyT9x", title: "6 Phone / Sign in to Jira", width: 402, height: 874 };

export default function SignInOnPhone() {
  return <PhoneSignIn tracker={TRACKERS.jira} given={{ site: "pennant.atlassian.net", email: "maya@pennant.dev" }} />;
}
