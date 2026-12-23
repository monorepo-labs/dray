/// Reading an issue list a page at a time.
import { invoke } from "@/lib/transport";

import type { Issue, IssuePage, IssuePriority, IssueQuery } from "@/types/events";

/// How many rows one page asks for: the most every tracker takes.
export const ISSUE_PAGE = 100;

const PRIORITIES: IssuePriority[] = ["urgent", "high", "medium", "low", "none"];
const filed = (issue: Issue) => Date.parse(issue.createdAt) || 0;

/// `more` joined onto `held`, one row per issue, in the order one long read
/// would have answered. The list draws under status headings, so a row lands
/// in its own group wherever its page came.
///
/// Linear orders each page by priority, and one GitLab page can hold several
/// hosts, so both are put back in order over the whole list. Neither GitHub's
/// nor a plugin's pages need it.
export function joinPages(held: Issue[], more: Issue[], query: IssueQuery): Issue[] {
  const seen = new Set(held.map((issue) => issue.identifier));
  // An issue filed between two reads moves the rest down a row.
  const rows = [...held, ...more.filter((issue) => !seen.has(issue.identifier))];
  if (query.tracker === "linear" && !query.settled) {
    return rows.sort((a, b) => PRIORITIES.indexOf(a.priority) - PRIORITIES.indexOf(b.priority));
  }
  return query.tracker === "gitlab" ? rows.sort((a, b) => filed(b) - filed(a)) : rows;
}

/// One page from `after`, or the first.
async function readPage(query: IssueQuery, after: string | null): Promise<IssuePage> {
  try {
    return await invoke<IssuePage>("list_issues_page", { query, after, limit: ISSUE_PAGE });
  } catch (e) {
    // The server is an older build until it goes idle and restarts itself.
    if (after !== null || !String(e).startsWith("unknown command")) throw e;
    const issues = await invoke<Issue[]>("list_issues", { query, limit: ISSUE_PAGE });
    return { issues, next: null, missing: [] };
  }
}

/// `query`'s list from its start, read `depth` rows deep: a list the reader has
/// loaded further down is read back as long as it was.
export async function readIssues(query: IssueQuery, depth = ISSUE_PAGE): Promise<IssuePage> {
  let page = await readPage(query, null);
  while (page.next !== null && page.issues.length < depth) page = await readMore(query, page);
  return page;
}

/// `held` with its next page joined on.
export async function readMore(query: IssueQuery, held: IssuePage): Promise<IssuePage> {
  const page = await readPage(query, held.next);
  return {
    issues: joinPages(held.issues, page.issues, query),
    next: page.next,
    missing: [...new Set([...held.missing, ...page.missing])],
  };
}
