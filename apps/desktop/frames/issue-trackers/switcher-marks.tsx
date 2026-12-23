import { IssuesPage } from "../_issue-trackers/issues";
import { IssuesWindow } from "../_issue-trackers/shell";

export const frame = { id: "PfARB", title: "2 Later / Switch, as a row of marks", width: 1280, height: 800, of: "issue-trackers/switcher" };

export default function SwitcherMarks() {
  return (
    <IssuesWindow>
      <IssuesPage marks />
    </IssuesWindow>
  );
}
