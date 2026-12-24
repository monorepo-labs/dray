/// What the New issue form holds, and what each tracker needs of it.
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { openOrClosed, trackerName } from "@/lib/trackerPlugins";
import type { IssueFilters, IssueGroup, IssuePriority, IssueTracker, IssueUnavailable, NewIssue } from "@/types/events";

export type IssueDraft = {
  tracker: IssueTracker;
  /// The project, repository or team it goes in, as the tracker names one.
  place: string | null;
  title: string;
  body: string;
  type: string | null;
  priority: IssuePriority;
  labels: string[];
};

const PLACES_KEY = "ade.newIssuePlace";

/// Where the last issue filed on `tracker` went, which the next one starts on.
export function readPlace(tracker: IssueTracker): string | null {
  return readLocalStorage<Record<string, string>>(PLACES_KEY, {})[tracker] ?? null;
}

export function rememberPlace(tracker: IssueTracker, place: string): void {
  writeLocalStorage(PLACES_KEY, { ...readLocalStorage<Record<string, string>>(PLACES_KEY, {}), [tracker]: place });
}

/// What `tracker` files an issue under, and what to call one.
export function placesOf(tracker: IssueTracker, filters: IssueFilters | null): { noun: string; places: IssueGroup[] } {
  if (tracker === "linear") return { noun: "team", places: filters?.teams ?? [] };
  if (tracker === "github") return { noun: "repository", places: filters?.teams ?? [] };
  if (tracker === "gitlab") return { noun: "project", places: filters?.teams ?? [] };
  return { noun: "project", places: filters?.projects ?? [] };
}

/// Where a draft goes: its own pick, else the only place there is.
export function placeFor(draft: IssueDraft, places: IssueGroup[]): string | null {
  return places.find((p) => p.id === draft.place)?.id ?? (places.length === 1 ? places[0].id : null);
}

/// The draft as the server takes it.
export function toNewIssue(draft: IssueDraft, place: string | null): NewIssue {
  const inTeam = draft.tracker === "linear" || openOrClosed(draft.tracker);
  return {
    title: draft.title.trim(),
    body: draft.body.trim() || null,
    team: inTeam ? place : null,
    project: inTeam ? null : place,
    type: draft.type,
    priority: draft.priority === "none" ? null : draft.priority,
    labels: draft.labels,
  };
}

/// Dray's own connection going down with a call still out, in the words of
/// servers.rs and transport.ts. "is not connected" is one that never went.
const DROPPED = /^(lost the connection to .+|the connection closed before the server answered|connection to dray-serve closed)$/;

/// A write no answer came back for may have landed, so sending it again can
/// make a second one. `unmade` in the server's cli.rs says the same.
export function unanswered(error: IssueUnavailable, tracker: IssueTracker, verb: "created" | "posted"): string | null {
  if (error.kind === "other" && DROPPED.test(error.detail)) {
    return `No answer came back, so this may have been ${verb}. Look in ${trackerName(tracker)} before you try again.`;
  }
  if (error.kind !== "offline") return null;
  return `${trackerName(tracker)} didn't answer, so this may have been ${verb}. Look there before you try again.`;
}

/// Where the reader can finish an issue Dray couldn't file. `held` is any
/// issue's address there, the one way to know a plugin's site.
export function trackerPage(tracker: IssueTracker, place: string | null, held: string | null): string | null {
  if (tracker === "github") return place ? `https://github.com/${place}/issues/new` : "https://github.com";
  if (tracker === "linear") return "https://linear.app";
  try {
    return held && new URL(held).origin;
  } catch {
    return null;
  }
}
