import { FlatDialog, SignInForm } from "../_issue-trackers/connect";
import { TRACKERS } from "../_issue-trackers/data";
import { Board, Shot } from "../_issue-trackers/shell";

export const frame = { id: "rjIw5", title: "3 Sign in / Jira and Trello, every state", width: 1400 };

const { jira, trello } = TRACKERS;
const MAYA = { site: "pennant.atlassian.net", email: "maya@pennant.dev", token: "ATATT3xFfGF0" };

export default function SignInStates() {
  return (
    <Board>
      <Shot caption="Jira, empty">
        <FlatDialog tracker={jira}>
          <SignInForm tracker={jira} />
        </FlatDialog>
      </Shot>
      <Shot caption="Jira, checking the sign-in">
        <FlatDialog tracker={jira}>
          <SignInForm tracker={jira} start={MAYA} state="checking" />
        </FlatDialog>
      </Shot>
      <Shot caption="Jira, refused">
        <FlatDialog tracker={jira}>
          <SignInForm tracker={jira} start={MAYA} state="refused" error="Jira refused this email and token. Check the email, or make a new token." />
        </FlatDialog>
      </Shot>
      <Shot caption="Trello, the token waits for the key">
        <FlatDialog tracker={trello}>
          <SignInForm tracker={trello} />
        </FlatDialog>
      </Shot>
      <Shot caption="Trello, the key opens the token's page">
        <FlatDialog tracker={trello}>
          <SignInForm tracker={trello} start={{ apiKey: "8f2c1b7de04a4c6b9d1e35f7a0c2486b" }} />
        </FlatDialog>
      </Shot>
      <Shot caption="Trello, the two values swapped">
        <FlatDialog tracker={trello}>
          <SignInForm
            tracker={trello}
            start={{ apiKey: "ATTA91c7e0d2", token: "8f2c1b7de04a" }}
            state="refused"
            error="That looks like a token in the API key's box. Swap the two."
          />
        </FlatDialog>
      </Shot>
    </Board>
  );
}
