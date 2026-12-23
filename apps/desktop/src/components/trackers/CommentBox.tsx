import { useState } from "react";

import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { asUnavailable, commentIssue, issueErrorText } from "@/hooks/useIssues";
import { unanswered } from "@/lib/newIssue";
import type { IssueTracker } from "@/types/events";

/// What is half written on each issue, kept while the reader looks at another.
const drafts = new Map<string, string>();

/// The comment field, one line until it is used, under the last comment.
export default function CommentBox({ issue, tracker }: { issue: { identifier: string; id: string }; tracker: IssueTracker }) {
  const [body, setBody] = useState(() => drafts.get(issue.id) ?? "");
  const [posting, setPosting] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  const write = (next: string) => {
    if (next) drafts.set(issue.id, next);
    else drafts.delete(issue.id);
    setBody(next);
  };
  const post = async () => {
    if (posting || !body.trim()) return;
    setPosting(true);
    setFailed(null);
    try {
      await commentIssue(issue, body.trim());
      write("");
    } catch (e) {
      const error = asUnavailable(e);
      setFailed(unanswered(error, tracker, "posted") ?? issueErrorText(error, tracker));
    } finally {
      setPosting(false);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-col gap-2 rounded-lg bg-(--veil-raised) p-2.5">
        <textarea
          rows={1}
          aria-label="Comment"
          value={body}
          placeholder="Add a comment"
          disabled={posting}
          onChange={(e) => write(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
            e.preventDefault();
            void post();
          }}
          className="block field-sizing-content max-h-60 w-full resize-none bg-transparent text-ui leading-5 outline-none placeholder:text-muted-foreground disabled:opacity-60"
        />
        {body && (
          <div className="flex items-center justify-end">
            <Button size="sm" disabled={posting || !body.trim()} onClick={() => void post()}>
              {posting && <Spinner className="size-3" />}
              {posting ? "Posting…" : "Comment"}
            </Button>
          </div>
        )}
      </div>
      {failed && <p className="text-ui break-words text-destructive">{failed}</p>}
    </div>
  );
}
