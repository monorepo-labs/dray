/// Which tracker the issue surfaces are reading, and which repository under
/// GitHub.
///
/// **One pick for the whole app, never a merged list.** Several trackers can be
/// connected at once, and folding their issues into one page would put two
/// unrelated workspaces under one set of headings — with no ordering that means
/// anything across them, since a Linear issue carries a priority and a GitHub
/// one does not. So the reader picks, on chips in the issues page's filter row
/// or on the header of the composer's `#` menu, and flipping either moves both.
///
/// A module store rather than `useLocalStorage`, for the reason [useTheme]
/// gives: several surfaces read this at once, and a per-hook copy would let the
/// page's chips and the composer's header disagree about which tracker is up.
///
/// [useTheme]: ../hooks/useTheme.ts
import { channel } from "@/lib/channel";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { subscribeTrackerPlugins, trackerPlugin, trackerPlugins } from "@/lib/trackerPlugins";
import type { IntegrationsView, IssueTracker } from "@/types/events";

const TRACKER_KEY = "ade.issueTracker";

/// Which repository the issues page is reading under GitHub. Its own key, since
/// it survives a trip through Linear and back — the alternative is the page
/// forgetting where it was every time the chip is flipped.
const REPO_KEY = "ade.issueRepo";

const TRACKERS: IssueTracker[] = ["linear", "github"];

const bumped = channel<void>();
// A plugin's pick stands only while it is installed, so its list moving is a
// pick that may have.
subscribeTrackerPlugins(() => bumped.emit());

/// Which trackers have something behind them. The shape [useIntegrations]
/// answers with, narrowed to the one question this file asks.
///
/// [useIntegrations]: ../hooks/useIntegrations.ts
/// GitLab joins once the page has a way to pick it (#1885); the server lists it
/// already.
/// A plugin's is keyed by its id.
export type Connected = { linear: boolean; github: boolean } & Record<string, boolean>;

/// `off` is absent on a server from before it.
type Accounts = Pick<IntegrationsView, "linear" | "github" | "plugins"> & Partial<Pick<IntegrationsView, "off">>;

export function connectedTrackers(integrations: Accounts | null): Connected {
  // Absent on a server from before plugins.
  const plugins = (integrations?.plugins ?? []).map((p) => [p.id, !!p.account]);
  // Off is off Issues alone: the account stays on `integrations` for the rest.
  const github = !!integrations?.github && !integrations.off?.includes("github");
  return { linear: !!integrations?.linear, github, ...Object.fromEntries(plugins) };
}

/// The stored pick, or Linear where nothing has been stored.
///
/// An unrecognised value reads as Linear rather than being kept: this is local
/// storage, so it can hold whatever a previous build wrote there. A plugin's
/// is kept until the installed ones have been read, or a launch would flip to
/// Linear and back.
export function readIssueTracker(): IssueTracker {
  const stored = readLocalStorage<IssueTracker>(TRACKER_KEY, "linear");

  if (TRACKERS.includes(stored)) return stored;
  const kept = trackerPlugins() === null ? /^[a-z][a-z0-9]+$/.test(stored) && stored !== "gitlab" : !!trackerPlugin(stored);
  return kept ? stored : "linear";
}

export function setIssueTracker(tracker: IssueTracker): void {
  writeLocalStorage(TRACKER_KEY, tracker);
  bumped.emit();
}

/// The repository the GitHub half is reading, or `null` for all of them — one
/// search across GitHub, the page's default (#2048).
export function readIssueRepo(): string | null {
  return readLocalStorage<string | null>(REPO_KEY, null) || null;
}

export function setIssueRepo(repo: string | null): void {
  writeLocalStorage(REPO_KEY, repo);
  bumped.emit();
}

export const subscribeIssueTracker = bumped.subscribe;

/// Which tracker is actually being read, given what is connected.
///
/// The pick is honoured only where there is something behind it: with one
/// tracker connected the effective one is whichever that is, whatever was
/// picked last — a reader who disconnects Linear should not land on an empty
/// page with a chip row that has nothing to flip to. With neither connected the
/// pick stands, since the page then draws its empty state and the pick is what
/// decides which half of it is offered.
/// Not used by the issues page any more, which honours the pick outright and
/// draws a connect pane for a tracker with nothing behind it — a switch whose
/// press is silently undone reads as broken. This is the composer's rule, where
/// there is no such pane and an unreadable list is the only other answer.
export function effectiveTracker(pick: IssueTracker, connected: Connected): IssueTracker {
  if (connected[pick]) return pick;
  if (connected.linear) return "linear";
  if (connected.github) return "github";

  return Object.keys(connected).find((id) => connected[id]) ?? pick;
}

/// Whether the chips are worth drawing **in the composer's `#` menu**, which is
/// the only caller left. There, a chip for a tracker with nothing behind it can
/// only produce a list that will not load — there is nowhere to put a connect
/// pane inside a sentence somebody is typing.
///
/// The issues page asks nothing and draws the switch always: it *has* somewhere
/// to send the press, and it is the one surface where somebody finds out the
/// second tracker exists at all.
export function canSwitchTracker(connected: Connected): boolean {
  return Object.values(connected).filter(Boolean).length > 1;
}

/// What the composer's `#` menu lists: issues, or pull requests.
export type MentionKind = "issues" | "prs";

const KIND_KEY = "ade.mentionKind";

/// The `#` menu's Issues / PRs pick, kept across launches like the tracker's.
export function readMentionKind(): MentionKind {
  return readLocalStorage<MentionKind>(KIND_KEY, "issues") === "prs" ? "prs" : "issues";
}

export function setMentionKind(kind: MentionKind): void {
  writeLocalStorage(KIND_KEY, kind);
  bumped.emit();
}

/// The repository each bot's `#` menu reads, by the bot's folder. A bot's
/// folder holds its notes and has no remote, so the reader picks one.
const BOT_REPO_KEY = "ade.botMentionRepo";

export function readBotRepo(folder: string): string | null {
  return readLocalStorage<Record<string, string>>(BOT_REPO_KEY, {})[folder] ?? null;
}

export function setBotRepo(folder: string, repo: string): void {
  writeLocalStorage(BOT_REPO_KEY, { ...readLocalStorage<Record<string, string>>(BOT_REPO_KEY, {}), [folder]: repo });
  bumped.emit();
}
