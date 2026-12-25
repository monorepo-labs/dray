/// Where the composer's `#` issue picker opens, what a pick writes into the
/// text, and how the issues page groups what it lists.
///
/// The third sibling of [slash.ts] and [mention.ts], and it is shaped like the
/// second: an issue tag is a word inside a sentence, can appear any number of
/// times, and has to be told apart from a colour (`#fff`) and from a markdown
/// heading. So the caret finds its own token here, exactly as a mention does.
///
/// The identifier's shape is what separates a tag from either — a team key and
/// a number. That rule lives twice, here and in Rust's `issue_tags`, because
/// the picker needs it before a prompt is sent and the backend needs it after;
/// the two are pinned by tests on both sides rather than by one calling the
/// other, which neither can.
///
/// [slash.ts]: ./slash.ts
/// [mention.ts]: ./mention.ts
import { channel } from "@/lib/channel";
import { addressTracker, parsePluginAddress } from "@/lib/trackerPlugins";
import type { Issue, IssueRef, IssueStateKind, IssueTracker } from "@/types/events";
import { openUrl } from "@tauri-apps/plugin-opener";

/// The tag token the caret is sitting in.
type IssueSpan = {
  start: number;
  end: number;
  /// Everything after the `#`, to the end of the token — not to the caret, so
  /// backing up to fix a typo filters on the corrected whole.
  query: string;
};

const SPACE = /\s/;

/// Punctuation a tag can open behind, so `(#DRA-53)` is a tag inside a
/// sentence rather than prose. Skipped rather than treated as part of the
/// token, and the *same* set Rust's `issue_tags` trims — the two decide
/// respectively what gets painted and what gets linked, and a word painted as a
/// tag that links nothing is the drift worth guarding against.
export const OPENERS = "([\"'";

/// Whether Return is on a bare `#` whose list is up with nothing in it: the
/// reader is still choosing, so it must not send.
export const bareIssueTag = (span: IssueSpan | null, menuOpen: boolean, rows: number): boolean =>
  menuOpen && rows === 0 && span?.query === "";

/// The tag being typed, or `null` when the caret isn't in one.
///
/// A bare `#` counts: it opens the picker on the reader's own assigned issues,
/// which is the list they most often want and the reason the empty query is not
/// treated as "nothing typed yet".
export function issueSpan(text: string, caret: number): IssueSpan | null {
  if (caret < 1 || caret > text.length) return null;

  let start = caret;
  while (start > 0 && !SPACE.test(text[start - 1])) start -= 1;

  // The walk stops at whitespace or the line's start, so landing on a `#` here
  // proves it opens a word — which is the whole of the `#fff`-mid-sentence
  // guard, exactly as the mention walk guards an email address. Bracketing
  // punctuation is stepped over first, since it opens the word too.
  while (start < text.length && OPENERS.includes(text[start])) start += 1;
  if (text[start] !== "#") return null;

  // A markdown heading is `#` followed by a space, so the token is the `#`
  // alone and the caret is behind it. That case is *allowed* to open the picker
  // — someone typing `# ` to make a heading has a picker flash open on one
  // keystroke, where refusing it would take the bare `#` list away entirely.

  let end = caret;
  while (end < text.length && !SPACE.test(text[end])) end += 1;

  return { start, end, query: text.slice(start + 1, end) };
}

/// Where a tag in a prompt goes when it is clicked. `App` installs one that
/// opens the issues page on it; a module slot rather than a prop, since the run
/// is drawn several components below anything that knows the page exists —
/// [`setLinkOpener`]'s own bargain, for the same reason.
///
/// [`setLinkOpener`]: ./openLink.ts
let opener: ((issue: IssueRef) => void) | null = null;

export function setIssueOpener(fn: ((issue: IssueRef) => void) | null): void {
  opener = fn;
}

/// A click on an issue tag in the transcript.
///
/// It opens **here**, on the issues page, where the reader can read the
/// description and move the status without leaving the conversation they are
/// in. ⌘-click (Ctrl elsewhere) leaves for the tracker — the same thing the
/// modifier means on an issue row, a file link and a link in the transcript.
/// With nothing installed to open it here, out there is the only answer left.
export function openIssue(
  issue: IssueRef,
  event?: { metaKey: boolean; ctrlKey: boolean },
): void {
  if (!event?.metaKey && !event?.ctrlKey && opener) {
    opener(issue);
    return;
  }
  if (issue.url) void openUrl(issue.url).catch(console.error);
}

/// The text of a tag: the identifier, then the title.
///
/// The same string Rust's `tag_text` writes when `--issue` names one, and both
/// are pinned — a tag picked from the menu and a tag appended by the CLI have
/// to be one shape, or the transcript draws two things for one idea.
///
/// The title is *in the text* rather than drawn beside it, and that is what
/// makes the whole feature cheap: the model reads it, the transcript reads it,
/// and the composer's chip takes its face from it.
export function issueTag(identifier: string, title: string): string {
  return title ? `#${identifier} ${title}` : `#${identifier}`;
}

/// Titles this app has written into a prompt, by identifier.
///
/// **Nothing closes an issue tag's title, so nothing can read its end back out
/// of the text.** A session tag is closed by `(uuid)` and can be matched by
/// shape; `#DRA-53 Some title` runs straight into the sentence after it, which
/// is exactly what makes it read as prose — right for the transcript, where the
/// title *is* words in a sentence, and useless to the composer's chip, which has
/// to know where the tag ends before it can draw it as one thing.
///
/// So the side that writes the title remembers it. Held in memory only, like the
/// draft it is written into: a tag in the box was either picked here this run,
/// or typed by hand — and a hand-typed `#DRA-53` genuinely has no title after it,
/// which is the same answer this gives.
const placedTitles = new Map<string, string>();

/// Records what was written after `#<identifier>`, so a chip can find its end.
export function rememberIssueTitle(identifier: string, title: string): void {
  if (title) placedTitles.set(identifier, title);
}

/// The remembered title, for [`withIssueTitles`] to check the text against.
export function placedIssueTitle(identifier: string): string | null {
  return placedTitles.get(identifier) ?? null;
}

/// The text with the tag at `span` replaced, and where the caret goes after.
///
/// A trailing space, because a tag is almost never the last thing typed and the
/// alternative is every reader pressing space themselves. Not added when one is
/// already there, or picking twice leaves a gap.
export function applyIssue(
  text: string,
  span: IssueSpan,
  identifier: string,
  title: string,
): { text: string; caret: number } {
  const tag = issueTag(identifier, title);
  const after = text.slice(span.end);
  const spaced = after.startsWith(" ") ? after : ` ${after}`;

  return {
    text: `${text.slice(0, span.start)}${tag}${spaced}`,
    caret: span.start + tag.length + 1,
  };
}

/// [`applyIssue`] for a pick that keeps the list open: the tag goes in front of
/// the token rather than over it, so the caret stays in `#query` and the list
/// goes on filtering on what was typed.
export function insertIssue(
  text: string,
  span: IssueSpan,
  caret: number,
  identifier: string,
  title: string,
): { text: string; caret: number } {
  const tag = `${issueTag(identifier, title)} `;

  return {
    text: `${text.slice(0, span.start)}${tag}${text.slice(span.start)}`,
    caret: caret + tag.length,
  };
}

/// The text with `[start, end)` taken out, and one space beside it, so removing
/// a tag leaves no double gap. The caret moves with the text it sat in.
export function cutRange(
  text: string,
  caret: number,
  start: number,
  end: number,
): { text: string; caret: number } {
  if (text[end] === " ") end += 1;
  else if (start > 0 && text[start - 1] === " ") start -= 1;

  return {
    text: text.slice(0, start) + text.slice(end),
    caret: caret >= end ? caret - (end - start) : Math.min(caret, start),
  };
}

/// `DRA-53` out of a token, or `null` when it isn't an identifier.
///
/// The frontend's copy of Rust's `parse_identifier`, and it has to agree with
/// it: this decides what the transcript paints as a tag, and that one decides
/// what actually gets linked. A word painted as a tag that links nothing is the
/// drift worth watching for.
export function parseIdentifier(text: string): string | null {
  // The GitHub shape first, because it is the narrower one — it needs a slash
  // and a `#`, neither of which a Linear identifier holds — and because the
  // same ordering is written in Rust's `parse_identifier`.
  //
  // Case is kept where Linear's is uppercased: GitHub is case-insensitive on a
  // slug, so uppercasing one would reach the same issue and leave the reader's
  // own sentence disagreeing with the repository they typed. A GitLab host is
  // the exception, lowercased as Rust names the issue.
  //
  // GitLab's nested groups add segments: `group/subgroup/project#12`.
  const repo = /^([A-Za-z0-9][\w.-]*(?::\d+)?(?:\/[\w.-]+)+)#(\d+)/.exec(text);
  if (repo) return `${gitlabHostLowered(repo[1])}#${repo[2]}`;

  const address = parsePluginAddress(text);
  if (address) return address;

  const match = /^([A-Za-z][A-Za-z0-9]*)-(\d+)/.exec(text);
  if (!match) return null;

  return `${match[1].toUpperCase()}-${match[2]}`;
}

/// Whether two identifiers name one issue, each read through
/// `parseIdentifier`. A link saved before GitLab hosts were lowercased keeps
/// its host's case (`Git.Corp:8443/g/p#5`), so an exact match against a fresh
/// parse turned that message's tag back into plain text.
export function sameIssue(a: string, b: string): boolean {
  if (addressTracker(a)) return a.toLowerCase() === b.toLowerCase();
  return (parseIdentifier(a) ?? a) === (parseIdentifier(b) ?? b);
}

/// Whether a tag written `identifier` names the issue `linked`. A bare
/// `#WEB-12` can name a plugin's `jira:WEB-12`, where that is the tracker
/// holding project `WEB`.
export function tagNames(linked: string, identifier: string): boolean {
  if (sameIssue(linked, identifier)) return true;
  return !!addressTracker(linked) && shortIdentifier(linked).toLowerCase() === identifier.toLowerCase();
}

/// The linked issue a tag written `identifier` names, one spelled exactly so
/// first: a Linear `WEB-12` wins over a `jira:WEB-12` beside it.
export function taggedIssue<T extends { identifier: string }>(issues: T[], identifier: string): T | undefined {
  return issues.find((i) => sameIssue(i.identifier, identifier)) ?? issues.find((i) => tagNames(i.identifier, identifier));
}

/// Whether two links name one issue, by identifier or by address. A nested
/// GitLab project's issue was saved as `a/b/c#5` before a tag's host was kept
/// and as `git.corp/a/b/c#5` after, and the same path on another host is
/// another issue, so only the address can say the two spellings are one.
export function sameIssueRef(a: Pick<IssueRef, "identifier" | "url">, b: Pick<IssueRef, "identifier" | "url">): boolean {
  return (!!a.url && a.url === b.url) || sameIssue(a.identifier, b.identifier);
}

/// A GitLab repo's leading host lowercased, its path as typed, as Rust's
/// `lower_host` does: the issue is named that way, so a tag typed
/// `Git.Corp:8443/g/p#5` must say the same to find its title. A first segment
/// holding a dot or a port is a host when the repo has three segments or more.
/// A GitHub owner never holds a dot.
function gitlabHostLowered(repo: string): string {
  const slash = repo.indexOf("/");
  const first = repo.slice(0, slash);
  const gitlab = repo.split("/").length >= 3 && /[.:]/.test(first);
  return gitlab ? first.toLowerCase() + repo.slice(slash) : repo;
}

/// What a row calls an issue when every row beside it is in the same
/// repository: `#12` rather than `owner/repo#12`.
///
/// Both surfaces that draw rows read one repository at a time — the issues page
/// by its own picker, the composer's `#` menu by the session's checkout — so
/// the slug is on every row saying the same thing, in the one column that has
/// no width to spare. The *tag* keeps it whole, since a prompt has no such
/// context and the identifier there is an address. A plugin's drops its
/// tracker's id for the same reason: `WEB-12` of `jira:WEB-12`.
export function shortIdentifier(identifier: string): string {
  const plugin = addressTracker(identifier);
  if (plugin) return identifier.slice(plugin.length + 1);

  const hash = identifier.lastIndexOf("#");

  return hash < 0 ? identifier : identifier.slice(hash);
}

/// Which tracker an identifier belongs to, read off its shape alone.
///
/// The frontend's copy of Rust's `IssueTracker::of`, and it decides what a tag
/// *opens* where that one decides what is *read*. Pinned on both sides, since
/// neither can call the other.
///
/// Three path segments or more is GitLab — `group/subgroup/project#12`, or
/// `gitlab.example.com/group/project#12` for a project with no subgroup —
/// since a GitHub repo is always `owner/name`.
export function trackerOf(identifier: string): IssueTracker {
  const plugin = addressTracker(identifier);
  if (plugin) return plugin;

  const hash = identifier.lastIndexOf("#");
  if (hash < 0) return "linear";
  return identifier.slice(0, hash).split("/").length >= 3 ? "gitlab" : "github";
}

/// What a write needs to name an issue.
export type IssueName = Pick<IssueRef, "tracker" | "identifier" | "id">;

/// One issue's key across every tracker: an id is unique only within its own,
/// and two plugins can both answer `1`.
export function issueKey(issue: Pick<IssueRef, "tracker" | "id">): string {
  return `${issue.tracker}:${issue.id}`;
}

/// The status buckets the issues page draws, in the order it draws them.
///
/// Keyed on the state's *kind* rather than its name: a name is per-team prose
/// ("Shipping", "In Review", "Icebox"), so grouping by it turns a list spanning
/// three teams into a dozen headings for what are really the same few states.
/// The kind is a fixed six-way vocabulary, which is what makes the grouping
/// stable across a whole workspace.
///
/// Started first and settled last — the order work moves through, which is also
/// the order attention should reach it in.
export const GROUPS: { key: IssueStateKind; label: string }[] = [
  { key: "started", label: "In Progress" },
  { key: "triage", label: "Triage" },
  { key: "unstarted", label: "Todo" },
  { key: "backlog", label: "Backlog" },
  { key: "completed", label: "Done" },
  { key: "canceled", label: "Cancelled" },
  // Last, because it only ever holds a state Linear added and we don't model —
  // rare, and never the thing the reader came for.
  { key: "other", label: "Other" },
];

/// Whether the work is over, either way it went. The frontend's copy of Rust's
/// `IssueStateKind::settled`, and it decides the same thing: which half of the
/// workspace an issue belongs to. Stated twice because neither side can call the
/// other — the backend splits the two reads, and the frontend has to know when a
/// status it just wrote moves a row from one to the other.
export function isSettled(kind: IssueStateKind): boolean {
  return kind === "completed" || kind === "canceled";
}

type IssueGrouping = {
  key: IssueStateKind;
  label: string;
  issues: Issue[];
};

/// `issues` bucketed by state, with empty buckets dropped.
///
/// Order *within* a bucket is left exactly as it arrived — the backend has
/// already sorted by priority, and re-sorting here would be a second opinion
/// about the same question.
export function groupIssues(issues: Issue[]): IssueGrouping[] {
  return GROUPS.map((group) => ({
    ...group,
    issues: issues.filter((issue) => issue.state.kind === group.key),
  })).filter((group) => group.issues.length > 0);
}

/// Which connection every cached issue read belongs to.
///
/// Bumped whenever the answer to "who are we, and what may we read" changes: a
/// key connected, a key disconnected, a reader pressing Refresh. Every issue
/// cache in the app — lists, opened bodies, fetched uploads — is stamped with
/// the generation it was read under, and a read that started under an older one
/// is refused rather than written.
///
/// It is the counter `usePrMarks` already keeps, for the same reason and against
/// the same failure. Clearing a cache is not enough on its own: a read issued
/// *before* the clear lands after it and puts the entry straight back, and the
/// damaging half is not the stale row but the stamp beside it, which tells every
/// later reader the answer is current and suppresses the read that would correct
/// it.
let reads = 0;

const bumped = channel<void>();

/// The generation a read starting now belongs to. Captured before the request
/// goes out and checked again before anything is written.
export function issueGeneration(): number {
  return reads;
}

/// Invalidates every issue read in the app, and answers with the generation that
/// replaces them.
export function newIssueGeneration(): number {
  reads += 1;
  bumped.emit();
  return reads;
}

/// For `useSyncExternalStore`, so a hook holding an answer read under the old
/// generation re-reads rather than sitting on it until something else happens to
/// remount it.
export const subscribeIssueGeneration = bumped.subscribe;

/// `issues` narrowed to those whose identifier or title holds `query`.
///
/// A deliberate approximation of Linear's own match, which also reads
/// descriptions and so can answer rows this cannot — the picker paints this
/// while the real read is in flight and replaces it with the server's answer
/// when that lands, so the cost of under-matching is a row appearing a moment
/// late rather than one going missing.
///
/// Identifier before title, and both case-insensitively: `#dra-53` is how the
/// tag gets typed, where the identifier is spelled `DRA-53`.
export function filterIssues(issues: Issue[], query: string): Issue[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return issues;

  return issues.filter(
    (issue) =>
      issue.identifier.toLowerCase().includes(needle) ||
      issue.title.toLowerCase().includes(needle),
  );
}
