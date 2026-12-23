import type { Issue, IssueLabel, IssuePriority, IssueState } from "@/types/events";

export type Field = {
  id: string;
  label: string;
  secret?: boolean;
  /// The page it is found on opens only once this other field is filled in.
  after?: string;
  link?: boolean;
};

export type Tracker = {
  id: string;
  name: string;
  /// Who made it, on a plugin.
  by?: string;
  installs?: string;
  /// Who is signed in already, through the tracker's own tool.
  signedIn?: string;
  /// Whose sign-in it is, once connected.
  account?: string;
  fields?: Field[];
};

export const TRACKERS: Record<string, Tracker> = {
  github: { id: "github", name: "GitHub", signedIn: "Signed in as maya-k", account: "maya-k" },
  linear: {
    id: "linear",
    name: "Linear",
    account: "Pennant, as Maya Kowalski",
    fields: [{ id: "key", label: "API key", secret: true, link: true }],
  },
  gitlab: { id: "gitlab", name: "GitLab", signedIn: "Signed in as maya.k", account: "maya.k" },
  jira: {
    id: "jira",
    name: "Jira",
    by: "monorepo-labs",
    installs: "1.2K",
    account: "pennant.atlassian.net, as Maya Kowalski",
    fields: [
      { id: "site", label: "Site" },
      { id: "email", label: "Email" },
      { id: "token", label: "API token", secret: true, link: true },
    ],
  },
  trello: {
    id: "trello",
    name: "Trello",
    by: "monorepo-labs",
    installs: "640",
    account: "Maya Kowalski",
    fields: [
      { id: "apiKey", label: "API key", link: true },
      { id: "token", label: "Token", secret: true, link: true, after: "apiKey" },
    ],
  },
  asana: { id: "asana", name: "Asana", by: "lenaortiz", installs: "318" },
  clickup: { id: "clickup", name: "ClickUp", by: "tomasdev", installs: "204" },
  shortcut: { id: "shortcut", name: "Shortcut", by: "piakoch", installs: "96" },
  plane: { id: "plane", name: "Plane", by: "arunv", installs: "71" },
};

export const BUILT_IN = ["github", "linear", "gitlab"].map((id) => TRACKERS[id]);
export const PLUGINS = ["jira", "trello", "asana", "clickup", "shortcut", "plane"].map((id) => TRACKERS[id]);

export const STATES: IssueState[] = [
  { id: "1", name: "Backlog", kind: "backlog", color: "#bec2c8" },
  { id: "2", name: "To Do", kind: "unstarted", color: "#e2e2e2" },
  { id: "3", name: "In Progress", kind: "started", color: "#4b8bff" },
  { id: "4", name: "In Review", kind: "started", color: "#4bce97" },
  { id: "5", name: "Done", kind: "completed", color: "#5e6ad2" },
];
export const TYPES: Record<string, IssueLabel> = {
  Bug: { name: "Bug", color: "#e2483d" },
  Story: { name: "Story", color: "#4bce97" },
  Task: { name: "Task", color: "#4b8bff" },
};
const LABELS: IssueLabel[] = [
  { name: "checkout", color: "#a2eeef" },
  { name: "mobile", color: "#d4a5ff" },
  { name: "billing", color: "#f2c94c" },
];
const PEOPLE = ["Maya Kowalski", "Theo Lindqvist", "Ines Carvalho", "Rahul Menon", "Dana Whitlock"];

/// The day every frame is drawn on, so "Yesterday" stays yesterday.
export const NOW = new Date("2026-12-23T15:20:00Z").getTime();
const DAY = 86_400_000;

function row(n: number, at: number, title: string, state: number, type: string, priority: IssuePriority, label: number, who: number): Issue {
  return {
    tracker: "jira",
    id: String(10000 + n),
    identifier: `jira:WEB-${n}`,
    title,
    url: `https://pennant.atlassian.net/browse/WEB-${n}`,
    state: STATES[state],
    priority,
    assignee: who < 0 ? null : { name: PEOPLE[who], avatar: null },
    author: { name: PEOPLE[(n + 2) % PEOPLE.length], avatar: null },
    labels: label < 0 ? [] : [LABELS[label]],
    team: "WEB",
    project: null,
    issueType: TYPES[type],
    createdAt: new Date(at).toISOString(),
    updatedAt: new Date(at + 7_200_000).toISOString(),
    pullRequests: n % 9 === 0 ? [n + 40] : [],
  };
}

const ago = (days: number) => NOW - days * DAY;
export const ISSUES: Issue[] = [
  row(1287, ago(0.1), "Checkout total is wrong after a coupon is removed", 2, "Bug", "urgent", 0, 0),
  row(1281, ago(1.1), "Safari signs people out when a tab is restored", 3, "Bug", "high", 1, 0),
  row(1274, ago(3.2), "Move receipts to the new email templates", 2, "Task", "medium", 2, 0),
  row(1286, ago(0.3), "Show tax before the last step", 1, "Story", "high", 0, 0),
  row(1279, ago(1.4), "Order history loads every order at once", 1, "Bug", "high", -1, 0),
  row(1268, ago(5), "Let people change the delivery date after paying", 1, "Story", "medium", 0, 0),
  row(1261, ago(6.1), "Keep the cart when someone signs in", 1, "Story", "medium", 1, 0),
  row(1255, ago(8), "Invoice PDF cuts off long product names", 1, "Bug", "low", 2, 0),
  row(1242, ago(12), "Try one-page checkout on phones", 0, "Story", "medium", 1, 0),
  row(1238, ago(13), "Remove the old coupon service", 0, "Task", "low", -1, 0),
  row(1219, ago(21), "Address lookup for Norway and Denmark", 0, "Story", "low", 0, 0),
  row(1204, ago(26), "Tidy up the names of checkout events", 0, "Task", "none", -1, 0),
];

const THINGS = ["Gift cards", "Refund emails", "The cart badge", "Saved addresses", "Card errors", "The order page", "Stock counts", "Search results", "Size guides", "Return labels", "Wishlists", "Product photos", "The price filter"];
const FAULTS: [string, string][] = [
  ["don't update until a reload", "Bug"],
  ["need a loading state", "Task"],
  ["should work without a mouse", "Story"],
  ["break with very long names", "Bug"],
  ["are slow on older phones", "Bug"],
  ["need a German translation", "Task"],
  ["should remember the last choice", "Story"],
];
const RANK: IssuePriority[] = ["medium", "low", "high", "none", "medium", "low", "urgent"];

/// 312 issues, newest first, the way a tracker answers them.
export const MANY: Issue[] = Array.from({ length: 312 }, (_, i) => {
  if (i < 3) return { ...ISSUES[[0, 3, 1][i]], assignee: { name: PEOPLE[i], avatar: null } };
  const thing = THINGS[(i * 5) % THINGS.length];
  const [fault, type] = FAULTS[(i * 3) % FAULTS.length];
  const one = thing.startsWith("The");
  const verb = one ? fault.replace("don't", "doesn't").replace("need ", "needs ").replace("break ", "breaks ").replace("are ", "is ") : fault;
  return row(1279 - i, ago(1.5 + i * 0.29), `${thing} ${verb}`, [1, 2, 0, 1, 3, 1, 0][i % 7], type, RANK[(i * 2) % 7], i % 4 === 0 ? i % 3 : -1, i % 5);
});

export const key = (issue: Issue) => issue.identifier.replace(/^[a-z]+:/, "");
