import { useSyncExternalStore } from "react";

import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { asUnavailable, commentIssue, issueErrorText } from "@/hooks/useIssues";
import { channel } from "@/lib/channel";
import { issueKey, type IssueName } from "@/lib/issue";
import { unanswered } from "@/lib/newIssue";
import type { IssueTracker } from "@/types/events";

type Draft = { body: string; posting: boolean; failed: string | null };
const EMPTY: Draft = { body: "", posting: false, failed: null };

/// The comment on each issue, kept while the reader looks at another. The post
/// itself is kept too, or coming back mid-post offers the same comment again.
const drafts = new Map<string, Draft>();
const drafted = channel<void>();

/// The comment field, one line until it is used, under the last comment.
export default function CommentBox({ issue, tracker }: { issue: IssueName; tracker: IssueTracker }) {
  const key = issueKey(issue);
  const { body, posting, failed } = useSyncExternalStore(drafted.subscribe, () => drafts.get(key) ?? EMPTY);

  const write = (patch: Partial<Draft>) => {
    drafts.set(key, { ...(drafts.get(key) ?? EMPTY), ...patch });
    drafted.emit();
  };
  const post = async () => {
    if (posting || !body.trim()) return;
    write({ posting: true, failed: null });
    try {
      await commentIssue(issue, body.trim());
      write(EMPTY);
    } catch (e) {
      const error = asUnavailable(e);
      write({ posting: false, failed: unanswered(error, tracker, "posted") ?? issueErrorText(error, tracker) });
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
          onChange={(e) => write({ body: e.currentTarget.value })}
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
