import { ExternalLink } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@/components/ui/button";

import { Board, Shot } from "../_issue-trackers/shell";
import { CommentBox, NewIssueForm } from "../_issue-trackers/write";

export const frame = { id: "XxwOH", title: "4 Write / When it waits or fails", width: 1400 };

const TITLE = "Coupon field loses focus on iPhone";
const BODY = "Tap the coupon field on the last step and the keyboard closes after one letter.";
const NOTE = "Found it. The discount is cached with the cart.";

function Card({ children }: { children: ReactNode }) {
  return <div className="rounded-xl border border-border bg-popover p-5 shadow-lg">{children}</div>;
}

const inJira = (
  <Button type="button" variant="outline" size="sm">
    Open Jira
    <ExternalLink />
  </Button>
);

export default function WriteStates() {
  return (
    <Board>
      <Shot caption="New issue, no project yet" className="w-[570px]">
        <Card>
          <NewIssueForm title={TITLE} body={BODY} project={null} />
        </Card>
      </Shot>
      <Shot caption="Being created" className="w-[570px]">
        <Card>
          <NewIssueForm title={TITLE} body={BODY} busy />
        </Card>
      </Shot>
      <Shot caption="Jira wants a field Dray doesn't have" className="w-[570px]">
        <Card>
          <NewIssueForm title={TITLE} body={BODY} failed="Jira: Website needs a Team on every new bug. Make this one in Jira." action={inJira} />
        </Card>
      </Shot>
      <Shot caption="No answer came back" className="w-[570px]">
        <Card>
          <NewIssueForm title={TITLE} body={BODY} failed="Jira didn't answer, so this may have been created. Look there before you try again." action={inJira} />
        </Card>
      </Shot>
      <Shot caption="Comment, before it is used" className="w-[380px]">
        <CommentBox />
      </Shot>
      <Shot caption="Comment, posting" className="w-[380px]">
        <CommentBox start={NOTE} state="posting" />
      </Shot>
      <Shot caption="Comment refused, words kept" className="w-[380px]">
        <CommentBox start={NOTE} failed="Jira: You can't comment on WEB-1287." />
      </Shot>
    </Board>
  );
}
