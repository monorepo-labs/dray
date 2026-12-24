import { useEffect, useState, type ReactNode } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ExternalLink, Shapes, Tag } from "lucide-react";

import IssueLabelChip from "@/components/IssueLabelChip";
import { PRIORITIES } from "@/components/IssueMenus";
import { IssuePriorityIcon, PRIORITY_LABEL } from "@/components/IssueStateIcon";
import TrackerIcon from "@/components/TrackerIcon";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { asUnavailable, createIssue, heldIssueUrl, issueErrorText } from "@/hooks/useIssues";
import type { OnIssues } from "@/lib/issueTracker";
import { placeFor, placesOf, readPlace, rememberPlace, toNewIssue, trackerPage, unanswered, type IssueDraft } from "@/lib/newIssue";
import { canCreate, hasPriority, trackerName } from "@/lib/trackerPlugins";
import { invoke } from "@/lib/transport";
import type { Issue, IssueFilters, IssueTracker } from "@/types/events";

/// What is being written, until it is cancelled or filed. Kept as it is typed:
/// the page can drop the form without closing it, when its tracker answers
/// signed out.
let kept: IssueDraft | null = null;
const written = (draft: IssueDraft) => !!(draft.title.trim() || draft.body.trim());

const blank = (tracker: IssueTracker, place: string | null): IssueDraft => ({
  tracker,
  place: place ?? readPlace(tracker),
  title: "",
  body: "",
  type: null,
  priority: "none",
  labels: [],
});

/// Files an issue on any tracker that takes one.
export default function NewIssueDialog({
  rows,
  tracker,
  place,
  onClose,
  onCreated,
}: {
  rows: OnIssues[];
  /// Where the page is, which a new draft starts on.
  tracker: IssueTracker;
  place: string | null;
  onClose: () => void;
  onCreated: (issue: Issue) => void;
}) {
  const trackers = rows.filter((r) => r.account && canCreate(r.id)).map((r) => r.id);
  const [draft, setDraft] = useState<IssueDraft>(() => {
    if (kept && trackers.includes(kept.tracker)) return kept;
    return trackers.includes(tracker) ? blank(tracker, place) : blank(trackers[0], null);
  });
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  const { filters, own, unread } = usePlaceFilters(draft.tracker, draft.place);
  const { noun, places } = placesOf(draft.tracker, filters);
  const at = placeFor(draft, places);
  // Until its own read lands, another place's labels and types are not this one's.
  const types = (own && filters?.issueTypes) || [];
  const labels = (own && filters?.labels) || [];
  const ready = !!draft.title.trim() && !!filters && (!!at || places.length === 0);

  // The one place there is becomes the pick, so its labels are read.
  useEffect(() => {
    if (at && at !== draft.place) setDraft((d) => ({ ...d, place: at }));
  }, [at, draft.place]);

  const set = (patch: Partial<IssueDraft>) => {
    const next = { ...draft, ...patch };
    kept = written(next) ? next : null;
    setDraft(next);
    setFailed(null);
  };
  const close = (cancel: boolean) => {
    if (busy) return;
    // A blank form leaves alone what a failed create put back behind it.
    if (written(draft)) kept = cancel ? null : draft;
    onClose();
  };
  const submit = async () => {
    if (busy || !ready) return;
    setBusy(true);
    setFailed(null);
    // Not offered again while it is on its way, or it could be filed twice.
    kept = null;
    try {
      const made = await createIssue(draft.tracker, toNewIssue(draft, at));
      if (at) rememberPlace(draft.tracker, at);
      onCreated(made);
      onClose();
    } catch (e) {
      kept ??= draft;
      const error = asUnavailable(e);
      setFailed(unanswered(error, draft.tracker, "created") ?? issueErrorText(error, draft.tracker));
      setBusy(false);
    }
  };
  const site = trackerPage(draft.tracker, at, heldIssueUrl(draft.tracker));
  const problem = failed ?? unread;
  const placeName = places.find((p) => p.id === at)?.name;

  return (
    <Dialog open onOpenChange={(open) => !open && close(false)}>
      <DialogContent
        className="max-w-xl"
        aria-describedby={undefined}
        showClose={!busy}
        dismissible={!busy}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          (e.currentTarget as HTMLElement).querySelector<HTMLInputElement>("[data-slot=input]")?.focus();
        }}
      >
        <DialogTitle className="sr-only">New issue</DialogTitle>
        <form
          className="flex min-w-0 flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
            e.preventDefault();
            void submit();
          }}
        >
          <div className="flex min-w-0 items-center gap-1.5 pr-8">
            <Pick
              name="Tracker"
              icon={<TrackerIcon tracker={draft.tracker} className="size-3.5" />}
              text={trackerName(draft.tracker)}
              disabled={busy}
              options={trackers.map((id) => ({ id, name: trackerName(id), icon: <TrackerIcon tracker={id} className="size-3.5" /> }))}
              on={[draft.tracker]}
              onPick={(id) =>
                id !== draft.tracker && set({ ...blank(id, id === tracker ? place : null), title: draft.title, body: draft.body })
              }
            />
            {(places.length > 0 || !filters) && !unread && (
              <Pick
                name={noun}
                text={placeName ?? `Pick a ${noun}`}
                unset={!placeName}
                disabled={busy || !places.length}
                options={places}
                on={at ? [at] : []}
                onPick={(id) => id !== at && set({ place: id, type: null, labels: [] })}
              />
            )}
          </div>
          <div className="flex flex-col gap-2">
            <Input
              aria-label="Title"
              value={draft.title}
              placeholder="Title"
              disabled={busy}
              onChange={(e) => set({ title: e.currentTarget.value })}
              className="h-auto rounded-none border-0 bg-transparent p-0 text-base font-medium focus-visible:ring-0 disabled:bg-transparent md:text-base dark:bg-transparent dark:disabled:bg-transparent"
            />
            <textarea
              aria-label="Description"
              value={draft.body}
              placeholder="Description"
              disabled={busy}
              onChange={(e) => set({ body: e.currentTarget.value })}
              className="block field-sizing-content max-h-80 min-h-32 w-full resize-none bg-transparent text-ui leading-5 outline-none placeholder:text-muted-foreground disabled:opacity-50"
            />
          </div>
          <div className="flex flex-wrap items-center gap-1.5 empty:hidden">
            {types.length > 0 && (
              <Pick
                name="Type"
                icon={draft.type ? <IssueLabelChip label={types.find((t) => t.name === draft.type) ?? { name: "", color: "" }} dot /> : <Shapes />}
                text={draft.type ?? "Type"}
                unset={!draft.type}
                disabled={busy}
                options={types.map((t) => ({ id: t.name, name: t.name, icon: <IssueLabelChip label={t} dot /> }))}
                on={draft.type ? [draft.type] : []}
                onPick={(type) => set({ type: type === draft.type ? null : type })}
              />
            )}
            {hasPriority(draft.tracker) && (
              <Pick
                name="Priority"
                icon={<IssuePriorityIcon priority={draft.priority} />}
                text={draft.priority === "none" ? "Priority" : PRIORITY_LABEL[draft.priority]}
                unset={draft.priority === "none"}
                disabled={busy}
                options={PRIORITIES.map((id) => ({ id, name: PRIORITY_LABEL[id], icon: <IssuePriorityIcon priority={id} /> }))}
                on={[draft.priority]}
                onPick={(priority) => set({ priority })}
              />
            )}
            {labels.length > 0 && (
              <Pick
                name="Labels"
                icon={<Tag />}
                text={draft.labels.join(", ") || "Labels"}
                unset={!draft.labels.length}
                disabled={busy}
                stayOpen
                options={labels.map((l) => ({ id: l.name, name: l.name, icon: <IssueLabelChip label={l} dot /> }))}
                on={draft.labels}
                onPick={(name) =>
                  set({ labels: draft.labels.includes(name) ? draft.labels.filter((l) => l !== name) : [...draft.labels, name] })
                }
              />
            )}
          </div>
          {problem && (
            <div className="flex items-start gap-3 text-ui">
              <p className="min-w-0 flex-1 break-words text-destructive">{problem}</p>
              {site && (
                <Button type="button" variant="outline" size="sm" onClick={() => void openUrl(site)}>
                  Open {trackerName(draft.tracker)}
                  <ExternalLink />
                </Button>
              )}
            </div>
          )}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" onClick={() => close(true)} disabled={busy}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !ready}>
              {busy && <Spinner />}
              {busy ? "Creating…" : "Create issue"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/// The places on `tracker`, and the labels and types of the one picked. The
/// places stay drawn while another's labels are read; `own` says those are in.
function usePlaceFilters(tracker: IssueTracker, place: string | null) {
  const [read, setRead] = useState<{ tracker: IssueTracker; place: string | null; filters: IssueFilters } | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  // A Linear team brings no labels or types of its own.
  const repo = tracker === "linear" ? null : place;
  useEffect(() => {
    let live = true;
    setUnread(null);
    const ask = (repo: string | null) =>
      invoke<IssueFilters>("list_issue_filters", { tracker, repo }).then((filters) => live && setRead({ tracker, place: repo, filters }));
    ask(repo)
      // A place that can't be read, the last one used since deleted say, still
      // leaves the others to pick from.
      .catch((e) => (repo ? ask(null) : Promise.reject(e)))
      .catch((e) => live && setUnread(issueErrorText(asUnavailable(e), tracker)));
    return () => {
      live = false;
    };
  }, [tracker, repo]);
  const held = read?.tracker === tracker ? read : null;
  return { filters: held?.filters ?? null, own: held?.place === repo, unread };
}

type Option<T extends string> = { id: T; name: string; icon?: ReactNode };

function Pick<T extends string>({
  name,
  icon,
  text,
  unset = false,
  disabled,
  options,
  on,
  onPick,
  stayOpen = false,
}: {
  name: string;
  icon?: ReactNode;
  text: string;
  unset?: boolean;
  disabled: boolean;
  options: Option<T>[];
  on: string[];
  onPick: (id: T) => void;
  /// For a menu that takes more than one.
  stayOpen?: boolean;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={disabled}
          aria-label={`${name}: ${text}`}
          className={unset ? "font-normal text-muted-foreground" : "font-normal"}
        >
          {icon}
          <span className="max-w-80 truncate">{text}</span>
          <ChevronDown className="size-3 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-80 w-auto max-w-96 min-w-60 overflow-y-auto">
        {options.map((option) => (
          <DropdownMenuCheckboxItem
            key={option.id}
            checked={on.includes(option.id)}
            onCheckedChange={() => onPick(option.id)}
            onSelect={(e) => stayOpen && e.preventDefault()}
          >
            {option.icon}
            <span className="truncate">{option.name}</span>
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
