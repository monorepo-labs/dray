import { useState, type ReactNode } from "react";
import { ChevronDown, ExternalLink, Tag, X } from "lucide-react";

import Avatar from "@/components/Avatar";
import IssueLabelChip from "@/components/IssueLabelChip";
import { PriorityMenu, StatusMenu } from "@/components/IssueMenus";
import { IssuePriorityIcon } from "@/components/IssueStateIcon";
import { IssueComposer, IssueStartContext, type IssueStarter } from "@/components/IssueStart";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import type { Issue } from "@/types/events";

import { key, STATES, TRACKERS, TYPES } from "./data";
import Mark from "./marks";

const BOX = "block w-full resize-none bg-transparent text-ui outline-none placeholder:text-muted-foreground field-sizing-content";

function Pick({ icon, children, unset = false }: { icon?: ReactNode; children: ReactNode; unset?: boolean }) {
  return (
    <Button type="button" variant="outline" size="sm" className={unset ? "font-normal text-muted-foreground" : "font-normal"}>
      {icon}
      {children}
      <ChevronDown className="size-3 opacity-60" />
    </Button>
  );
}

/// A new issue's fields. What the tracker has none of isn't drawn, so Trello's
/// ends at its list and labels.
export function NewIssueForm({
  title: firstTitle = "",
  body: firstBody = "",
  project = "Website",
  failed,
  action,
  busy = false,
}: {
  title?: string;
  body?: string;
  project?: string | null;
  failed?: string;
  action?: ReactNode;
  busy?: boolean;
}) {
  const [title, setTitle] = useState(firstTitle);
  const [body, setBody] = useState(firstBody);
  return (
    <form className="flex flex-col gap-4" onSubmit={(e) => e.preventDefault()}>
      <div className="flex items-center gap-1.5">
        <Pick icon={<Mark id="jira" className="size-3.5" />}>{TRACKERS.jira.name}</Pick>
        <Pick unset={!project}>{project ?? "Pick a project"}</Pick>
      </div>
      <div className="flex flex-col gap-2">
        <Input
          aria-label="Title"
          value={title}
          placeholder="Title"
          disabled={busy}
          onChange={(e) => setTitle(e.currentTarget.value)}
          className="h-auto rounded-none border-0 bg-transparent p-0 text-base font-medium focus-visible:ring-0 disabled:bg-transparent md:text-base dark:bg-transparent dark:disabled:bg-transparent"
        />
        <textarea
          aria-label="Description"
          value={body}
          placeholder="Describe it. Markdown works."
          disabled={busy}
          onChange={(e) => setBody(e.currentTarget.value)}
          className={`${BOX} max-h-80 min-h-32 leading-5 disabled:opacity-50`}
        />
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <Pick icon={<IssueLabelChip label={TYPES.Bug} dot />}>Bug</Pick>
        <Pick icon={<IssuePriorityIcon priority="high" />}>High</Pick>
        <Pick icon={<Tag />} unset>
          Labels
        </Pick>
      </div>
      {failed && (
        <div className="flex items-start gap-3 text-ui">
          <p className="min-w-0 flex-1 text-destructive">{failed}</p>
          {action}
        </div>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost">
          Cancel
        </Button>
        <Button type="submit" disabled={busy || !title.trim() || !project}>
          {busy && <Spinner />}
          {busy ? "Creating…" : "Create issue"}
        </Button>
      </div>
    </form>
  );
}

type Said = { by: string; when: string; body: string };

/// The comment field, one line until it is used, under the last comment.
export function CommentBox({ start = "", state = "idle", failed, onPost }: { start?: string; state?: "idle" | "posting"; failed?: string; onPost?: (body: string) => void }) {
  const [body, setBody] = useState(start);
  const posting = state === "posting";
  const open = !!body || posting;
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-col gap-2 rounded-lg bg-(--veil-raised) p-2.5">
        <textarea
          rows={1}
          aria-label="Comment"
          value={body}
          placeholder="Add a comment"
          disabled={posting}
          onChange={(e) => setBody(e.currentTarget.value)}
          className={`${BOX} max-h-60 leading-5 disabled:opacity-60`}
        />
        {open && (
          <div className="flex items-center justify-end">
            <Button
              size="sm"
              disabled={posting}
              onClick={() => {
                onPost?.(body);
                setBody("");
              }}
            >
              {posting && <Spinner className="size-3" />}
              {posting ? "Posting…" : "Comment"}
            </Button>
          </div>
        )}
      </div>
      {failed && <p className="text-ui text-destructive">{failed}</p>}
    </div>
  );
}

export function Comment({ by, when, body }: Said) {
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-1.5 text-ui text-muted-foreground">
        <Avatar src={null} name={by} />
        <span className="text-foreground">{by}</span>
        <span>{when}</span>
      </div>
      <p className="text-chat">{body}</p>
    </div>
  );
}

const THREAD: Said[] = [
  { by: "Theo Lindqvist", when: "5h", body: "It only happens when the coupon covers shipping. Without that, the total is right." },
  { by: "Ines Carvalho", when: "2h", body: "Support has had four of these since Monday. All on phones." },
];

const bot = { id: "storefront", name: "Storefront", path: "/Users/maya/.dray/bots/storefront", created: "2026-11-02T09:00:00Z", avatar: null };
const starter = {
  machinesFor: () => null,
  projects: [],
  onAttached: () => {},
  bots: [bot],
  start: async () => {},
  send: async () => {},
  tasksFor: () => [],
  botOf: () => undefined,
  onOpenTask: () => {},
  statusOf: () => "",
  onShowTasks: () => {},
} as unknown as IssueStarter;

/// An opened issue beside the list: today's pane, with a comment field at the
/// end of the conversation. The box at the foot still starts work.
export function IssuePane({ issue, draft }: { issue: Issue; draft?: string }) {
  const [said, setSaid] = useState(THREAD);
  return (
    <IssueStartContext.Provider value={starter}>
      <aside className="flex min-h-0 w-[420px] shrink-0 flex-col">
        <div className="flex items-center gap-2 px-3 py-2.5 text-ui">
          <PriorityMenu issue={issue} priority={issue.priority} />
          <span className="shrink-0 font-medium tabular-nums">{key(issue)}</span>
          <StatusMenu issue={issue} state={issue.state} states={STATES} />
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{issue.title}</span>
          <Button variant="ghost" size="icon-sm" aria-label="Open in Jira" className="text-muted-foreground">
            <ExternalLink className="size-3.5" />
          </Button>
          <Button variant="ghost" size="icon-sm" aria-label="Close" className="text-muted-foreground">
            <X className="size-3.5" />
          </Button>
        </div>
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-3">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-ui text-muted-foreground">
            <span className="flex items-center gap-1.5">
              <Avatar src={null} name="Theo Lindqvist" />
              Theo Lindqvist opened this
            </span>
            <span className="flex items-center gap-1.5">
              <IssueLabelChip label={TYPES.Bug} dot />
              Bug
            </span>
            {issue.labels.map((l) => (
              <IssueLabelChip key={l.name} label={l} />
            ))}
          </div>
          <p className="text-chat">
            Take a coupon off in the last step and the total keeps the discount until the page is reloaded. The receipt has the right amount.
          </p>
          <div className="flex flex-col gap-3 border-t border-border pt-3">
            {said.map((c) => (
              <Comment key={c.body} {...c} />
            ))}
            <CommentBox start={draft} onPost={(body) => setSaid((all) => [...all, { by: "Maya Kowalski", when: "now", body }])} />
          </div>
        </div>
        <IssueComposer issue={issue} />
      </aside>
    </IssueStartContext.Provider>
  );
}
