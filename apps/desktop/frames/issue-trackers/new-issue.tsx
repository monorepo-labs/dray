import { useState } from "react";

import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";

import { IssuesPage } from "../_issue-trackers/issues";
import { IssuesWindow } from "../_issue-trackers/shell";
import { NewIssueForm } from "../_issue-trackers/write";

export const frame = { id: "USHip", title: "4 Write / New issue", width: 1280, height: 800 };

export default function NewIssue() {
  const [open, setOpen] = useState(true);
  return (
    <IssuesWindow>
      <IssuesPage onNew={() => setOpen(true)} />
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-xl" aria-describedby={undefined} onOpenAutoFocus={(e) => e.preventDefault()}>
          <DialogTitle className="sr-only">New issue</DialogTitle>
          <NewIssueForm title="Coupon field loses focus on iPhone" body={"Tap the coupon field on the last step and the keyboard closes after one letter.\n\n- iPhone 15, Safari\n- Works on Android"} />
        </DialogContent>
      </Dialog>
    </IssuesWindow>
  );
}
