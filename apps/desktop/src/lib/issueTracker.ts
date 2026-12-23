/// Which tracker the issue surfaces are reading, and which repository under
/// GitHub.
///
/// **One pick for the whole app, never a merged list.** Several trackers can be
/// connected at once, and folding their issues into one page would put two
/// unrelated workspaces under one set of headings — with no ordering that means
/// anything across them, since a Linear issue carries a priority and a GitHub
/// one does not. So the reader picks, from the issues page's title or on the
/// header of the composer's `#` menu, and flipping either moves both.
///
/// A module store rather than `useLocalStorage`, for the reason [useTheme]
/// gives: several surfaces read this at once, and a per-hook copy would let the
/// page and the composer's header disagree about which tracker is up.
///
/// [useTheme]: ../hooks/useTheme.ts
import { channel } from "@/lib/channel";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { subscribeTrackerPlugins, trackerPlugin, trackerPlugins } from "@/lib/trackerPlugins";
import type { IntegrationsView, IssueTracker, TrackerAccount } from "@/types/events";

const TRACKER_KEY = "ade.issueTracker";

/// Which repository the issues page is reading under GitHub. Its own key, since
/// it survives a trip through Linear and back — the alternative is the page
/// forgetting where it was every time the chip is flipped.
const REPO_KEY = "ade.issueRepo";

const TRACKERS: IssueTracker[] = ["linear", "github", "gitlab"];

const bumped = channel<void>();
// A plugin's pick stands only while it is installed, so its list moving is a
// pick that may have.
subscribeTrackerPlugins(() => bumped.emit());

/// Which trackers have something behind them to read, keyed by id: what the
/// composer's `#` menu offers. The Issues page asks [trackersOnIssues].
export type Connected = { linear: boolean; github: boolean } & Record<string, boolean>;

/// The fields a server from before each of them leaves out are optional.
type Accounts = Pick<IntegrationsView, "linear" | "github" | "plugins"> &
  Partial<Pick<IntegrationsView, "gitlab" | "gitlabReading" | "off" | "on">>;

export function connectedTrackers(integrations: Accounts | null): Connected {
  const plugins = (integrations?.plugins ?? []).map((p) => [p.id, !!p.account]);
  return {
    linear: !!integrations?.linear,
    // `gh` alone is enough for a tag, picked for the Issues page or not.
    github: !!integrations?.github && !integrations.off?.includes("github"),
    gitlab: !!integrations?.gitlab && !!integrations.on?.includes("gitlab"),
    ...Object.fromEntries(plugins),
  };
}

/// A tracker on the Issues page. `account` is `null` where its CLI is signed
/// out, which `reading` says is not known yet.
export type OnIssues = { id: IssueTracker; account: TrackerAccount | null; reading?: boolean };

/// What the page's dropdown lists: everything connected, bar a GitHub or GitLab
/// sign-in nobody put there. One signed out since stays, to be mended.
export function trackersOnIssues(integrations: Accounts | null): OnIssues[] {
  if (!integrations) return [];
  const { linear, github, gitlab, off, on, plugins } = integrations;
  const rows: OnIssues[] = [];
  if (linear) rows.push({ id: "linear", account: linear });
  if (on ? on.includes("github") : github && !off?.includes("github")) rows.push({ id: "github", account: github });
  if (on?.includes("gitlab")) rows.push({ id: "gitlab", account: gitlab ?? null, reading: integrations.gitlabReading });
  for (const p of plugins ?? []) if (p.account) rows.push({ id: p.id, account: p.account });
  return rows;
}

/// The page's tracker: the pick while it is on Issues, else the first that is.
export function trackerOnPage(pick: IssueTracker, rows: OnIssues[]): OnIssues | null {
  return rows.find((r) => r.id === pick) ?? rows[0] ?? null;
}

/// Whose sign-in it is, as one line. GitHub and GitLab are a login on a host.
export function accountLine({ tracker, userId, userName, orgName }: TrackerAccount): string {
  if (tracker === "github" || tracker === "gitlab") return userId;
  return orgName && userName ? `${orgName}, as ${userName}` : orgName || userName;
}

const CARRIED_KEY = "ade.issueTrackerCarried";

/// Whether this app read GitHub issues before the page asked which trackers go
/// on it, so the update leaves them there. Asked once: what is stored after it
/// is a pick made on the new page.
export function carryGithub(integrations: Accounts): boolean {
  const { on, off, github } = integrations;
  // An older server has no such list, and goes on showing GitHub by itself.
  if (!on || readLocalStorage<boolean>(CARRIED_KEY, false)) return false;
  const used = readLocalStorage<string | null>(TRACKER_KEY, null) === "github" || !!readIssueRepo();
  const undecided = !on.includes("github") && !off?.includes("github");
  // Signed out for now: asked again once it is known whether that was all.
  if (used && undecided && !github) return false;
  writeLocalStorage(CARRIED_KEY, true);
  return used && undecided;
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
  const kept = trackerPlugins() === null ? /^[a-z][a-z0-9]+$/.test(stored) : !!trackerPlugin(stored);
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

/// Which tracker the composer's `#` menu reads: the pick while it is
/// connected, else the first that is, since a menu inside a sentence has
/// nowhere to connect one.
export function effectiveTracker(pick: IssueTracker, connected: Connected): IssueTracker {
  if (connected[pick]) return pick;
  if (connected.linear) return "linear";
  if (connected.github) return "github";

  return Object.keys(connected).find((id) => connected[id]) ?? pick;
}

/// Whether the `#` menu has a second tracker to switch to.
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
