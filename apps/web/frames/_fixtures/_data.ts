// Sample data shared by the screens' fixtures: the GitHub repo the nav's star
// count reads, and one signed-in reader with two orgs, as Better Auth returns them.

export const REPO = {
  id: 1029384756,
  name: "dray",
  full_name: "monorepo-labs/dray",
  private: false,
  html_url: "https://github.com/monorepo-labs/dray",
  description: "A free, open-source agentic development environment for every coding agent.",
  default_branch: "main",
  stargazers_count: 2340,
  watchers_count: 2340,
  forks_count: 118,
  open_issues_count: 64,
  license: { key: "apache-2.0", name: "Apache License 2.0", spdx_id: "Apache-2.0" },
  owner: { login: "monorepo-labs", type: "Organization" },
};

const joined = new Date("2026-03-02T09:14:00Z");

export const USER = {
  id: "usr_7Qd2mK",
  name: "Maya Okafor",
  email: "maya@okafor.dev",
  emailVerified: true,
  image: null,
  username: "maya",
  createdAt: joined,
  updatedAt: new Date("2026-11-28T16:40:00Z"),
};

export const SESSION = {
  user: USER,
  session: {
    id: "ses_4fP9xL",
    userId: USER.id,
    token: "mirror",
    expiresAt: new Date("2027-01-18T10:00:00Z"),
    createdAt: new Date("2026-12-18T10:00:00Z"),
    updatedAt: new Date("2026-12-18T10:00:00Z"),
    ipAddress: "203.0.113.24",
    userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
    activeOrganizationId: "org_k3Lm8a",
  },
};

export const ORGS = [
  { id: "org_k3Lm8a", name: "Okafor Labs", slug: "okafor-labs", logo: null, createdAt: joined, metadata: null },
  { id: "org_p2Rt5b", name: "Maya Okafor", slug: "maya", logo: null, createdAt: joined, metadata: null },
];

const member = (id: string, userId: string, role: string, name: string, email: string) => ({
  id,
  organizationId: ORGS[0].id,
  userId,
  role,
  createdAt: joined,
  user: { id: userId, name, email, image: null },
});

export const FULL_ORG = {
  ...ORGS[0],
  members: [
    member("mem_1", USER.id, "owner", USER.name, USER.email),
    member("mem_2", "usr_9Hs1vB", "admin", "Jonas Lindqvist", "jonas@okaforlabs.com"),
    member("mem_3", "usr_2Wc7nE", "member", "Priya Raman", "priya@okaforlabs.com"),
  ],
  invitations: [],
};

/// What `loadOrg` hands a page: the org, its reader, and what they may do.
export const LOADED_ORG = { session: SESSION, org: FULL_ORG, isOwner: true, canManage: true };

const days = (n: number) => new Date(Date.now() - n * 86_400_000);

const SERVERS = [
  { id: "srv_mac", name: "Maya's MacBook Pro", linkedAt: new Date("2026-11-03T12:00:00Z"), linkedBy: "Maya Okafor" },
  { id: "srv_box", name: "build-box (Hetzner)", linkedAt: new Date("2026-10-21T08:30:00Z"), linkedBy: "Jonas Lindqvist" },
  { id: "srv_mini", name: "Office Mac mini", linkedAt: new Date("2026-09-14T15:05:00Z"), linkedBy: null },
];

const DEVICES = [
  { id: "aps_1", name: "Maya's MacBook Pro", app: "desktop", createdAt: days(40), lastUsedAt: days(0), ip: "203.0.113.24", location: "Lisbon, PT" },
  { id: "aps_2", name: "iPhone 16 Pro", app: "ios", createdAt: days(21), lastUsedAt: days(2), ip: "198.51.100.7", location: "Lisbon, PT" },
  { id: "aps_3", name: "build-box", app: "cli", createdAt: days(60), lastUsedAt: null, ip: "192.0.2.80", location: null },
];

const MEMBERSHIPS = ORGS.map((o) => ({ id: o.id, name: o.name, slug: o.slug, role: "owner" }));

/// `pool.query`, answered by which table the SQL reads; writes answer no rows.
export async function query(sql: string) {
  const rows = /from server s/.test(sql)
    ? SERVERS
    : /from app_session/.test(sql) && /^\s*select/.test(sql)
      ? DEVICES
      : /from server_link/.test(sql)
        ? [{ name: "build-box", currentOrg: null, open: true }]
        : /from member m/.test(sql)
          ? MEMBERSHIPS
          : [];
  return { rows, rowCount: rows.length };
}

export const POOL = { query };

// The real values from src/lib/link.ts, which Mirror stands in for as a whole.
export const SERVER_LINK_LIVE = `s."lastUsedAt" > now() - make_interval(days => 90)`;
export const APP_TOKEN_LIVE = `a."createdAt" > now() - make_interval(days => 90)`;
export const normalizeCode = (typed: string) => typed.replace(/[^a-z0-9]/gi, "").toUpperCase();
export const showCode = (code: string) => `${code.slice(0, 4)}-${code.slice(4)}`;
export const managesServers = (role: string) => role.split(",").some((r) => r === "owner" || r === "admin");

/// Two releases as `loadChangelog` parses them out of apps/desktop/CHANGELOG.md.
export const CHANGELOG = [
  {
    version: "0.51.0",
    date: "2026-12-19",
    notify: true,
    beta: false,
    sections: [
      {
        kind: "new",
        items: [
          {
            title: "Import sessions",
            body: "Bring your past sessions from Claude Code, Codex, pi, omp, OpenCode, Grok and fx, and carry on any of them.",
            media: [{ kind: "image", url: "https://www.drayhq.com/changelog/import-sessions.png", alt: "Claude Code, Codex, pi, omp, OpenCode, Grok and fx, flowing into Dray" }],
            highlight: null,
          },
          {
            title: "omp is built in",
            body: "Pick it like any agent, with its models, plans and slash commands.",
            media: [{ kind: "image", url: "https://www.drayhq.com/changelog/omp-logo.png", alt: "omp's logo" }],
            highlight: null,
          },
        ],
      },
      { kind: "fixed", items: [{ title: null, body: "Relayed reconnects no longer burn CPU loading certificates.", media: [], highlight: null }] },
    ],
  },
  {
    version: "0.50.0",
    date: "2026-12-18",
    notify: true,
    beta: false,
    sections: [
      {
        kind: "new",
        items: [
          {
            title: "Run any agent that speaks ACP, even your own",
            body: "Add one from the ACP registry or as your own command, like omp, and give it tasks like any other agent.",
            media: [{ kind: "image", url: "https://www.drayhq.com/changelog/acp-agent-logos.png", alt: "The logos of the 44 ACP agents Dray runs" }],
            highlight: null,
          },
          {
            title: "Plug in any sandbox provider",
            body: "A plugin brings a provider in beside Boat, and tasks run on it the same way. Cubicle is the first.",
            media: [{ kind: "image", url: "https://www.drayhq.com/changelog/sandbox-plugins.png", alt: "Boat, Instabox, Agent37 and E2B, Cubicle plugged in, and an empty slot for yours" }],
            highlight: null,
          },
        ],
      },
    ],
  },
] as const;
