import { IssuesPage } from "../_issue-trackers/issues";
import { IssuesWindow } from "../_issue-trackers/shell";

export const frame = { id: "WzbRa", title: "2 Later / Switch between five trackers", width: 1280, height: 800, status: "final" };

export default function Switcher() {
  return (
    <IssuesWindow>
      <IssuesPage open refused="trello" />
    </IssuesWindow>
  );
}
