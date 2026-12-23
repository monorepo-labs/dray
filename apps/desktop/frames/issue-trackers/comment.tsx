import { ISSUES } from "../_issue-trackers/data";
import { IssuesPage } from "../_issue-trackers/issues";
import { IssuesWindow } from "../_issue-trackers/shell";
import { IssuePane } from "../_issue-trackers/write";

export const frame = { id: "3EJmg", title: "4 Write / Comment on an issue", width: 1440, height: 800 };

export default function CommentOnIssue() {
  return (
    <IssuesWindow panel={<IssuePane issue={ISSUES[0]} draft="Found it. The discount is cached with the cart. I'll have a fix up today." />}>
      <IssuesPage picked={ISSUES[0].identifier} />
    </IssuesWindow>
  );
}
