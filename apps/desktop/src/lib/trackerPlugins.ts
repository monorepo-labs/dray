/// The issue trackers plugged into this server (#1885), held where every issue
/// surface can ask what one is called, what it can do and how it is drawn. The
/// built-in three answer the same questions here, so no caller has to ask which
/// kind it holds.
import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import type { IssueScope, IssueTracker, TrackerField, TrackerPlugin } from "@/types/events";

const BUILT_IN: Record<string, string> = { linear: "Linear", github: "GitHub", gitlab: "GitLab" };

/// `null` until the first read lands, which is not the same as none installed.
let plugins: TrackerPlugin[] | null = null;
const changed = channel<void>();

export function setTrackerPlugins(next: TrackerPlugin[] | null): void {
  plugins = next;
  changed.emit();
}

export const subscribeTrackerPlugins = changed.subscribe;

export function trackerPlugins(): TrackerPlugin[] | null {
  return plugins;
}

export function useTrackerPlugins(): TrackerPlugin[] {
  return useSyncExternalStore(subscribeTrackerPlugins, trackerPlugins) ?? NONE;
}

/// Fired once the app itself has installed or removed a plugin, so what is
/// installed is read again. The CLI's changes arrive as `plugins_changed`.
export const trackersMoved = channel<void>();

const NONE: TrackerPlugin[] = [];

export function trackerPlugin(id: IssueTracker): TrackerPlugin | null {
  return plugins?.find((p) => p.id === id) ?? null;
}

export function isPluginTracker(tracker: IssueTracker): boolean {
  return !(tracker in BUILT_IN);
}

export function trackerName(tracker: IssueTracker): string {
  return BUILT_IN[tracker] ?? trackerPlugin(tracker)?.name ?? tracker;
}

/// Whether issues there have a priority a reader can set. GitHub's have none.
export function hasPriority(tracker: IssueTracker): boolean {
  return tracker === "linear" || !!trackerPlugin(tracker)?.commands.includes("priority");
}

/// Whether issues there are open or closed and nothing between, so a list of
/// them is one or the other rather than groups by status.
export function openOrClosed(tracker: IssueTracker): boolean {
  return tracker === "github" || tracker === "gitlab";
}

const can = (tracker: IssueTracker, command: string) =>
  tracker in BUILT_IN || !!trackerPlugin(tracker)?.commands.includes(command);

export const canCreate = (tracker: IssueTracker): boolean => can(tracker, "create");
export const canComment = (tracker: IssueTracker): boolean => can(tracker, "comment");

const SCOPE_LABELS: Record<IssueScope, string> = {
  assigned: "Assigned to me",
  created: "Created",
  all: "All",
  involved: "Involves me",
};

/// The chips a plugin's list offers, the first of them its default.
export function pluginScopes(tracker: IssueTracker): { value: IssueScope; label: string }[] {
  const scopes = trackerPlugin(tracker)?.scopes ?? ["assigned", "all"];
  return scopes.map((value) => ({ value, label: SCOPE_LABELS[value] }));
}

/// `jira:WEB-12` out of a token, where that plugin is installed. Rust's
/// `plugin::parse_address`, asked of the same list.
export function parsePluginAddress(text: string): string | null {
  const match = /^([A-Za-z][A-Za-z0-9]{1,31}):([\w.-]+)(.?)/.exec(text);
  if (!match || "/#:@".includes(match[3] || " ")) return null;
  const id = match[1].toLowerCase();
  const key = match[2].replace(/[._-]+$/, "");
  if (!trackerPlugin(id) || !/^[A-Za-z0-9]/.test(key) || key.length > 64) return null;
  return `${id}:${key}`;
}

/// The plugin a stored identifier names, by its shape alone: one since removed
/// still has to read as its own tracker's.
export function addressTracker(identifier: string): string | null {
  return /^([a-z][a-z0-9]{1,31}):[A-Za-z0-9][\w.-]*$/.exec(identifier)?.[1] ?? null;
}

/// A field's page, with another field's answer put in where it names one.
/// `null` while that one is empty. Rust's `field_url`.
export function fieldUrl(field: TrackerField, given: Record<string, string>): string | null {
  let url = field.url;
  for (let at = url?.indexOf("{") ?? -1; url && at >= 0; at = url.indexOf("{")) {
    const end = url.indexOf("}", at);
    if (end < 0) return null;
    const value = (given[url.slice(at + 1, end)] ?? "").trim().replace(/\/+$/, "");
    if (!value) return null;
    // At the front it is an address; anywhere else it goes in a query.
    const put = at > 0 ? encodeURIComponent(value) : value.includes("://") ? value : `https://${value}`;
    url = url.slice(0, at) + put + url.slice(end + 1);
  }
  return url && /^https?:\/\//.test(url) ? url : null;
}
