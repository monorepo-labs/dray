import { createSign } from "node:crypto";

/// The Dray GitHub App's calls for Dray Cloud (#1792). The app's key never
/// leaves the control plane: a machine only ever holds an installation token
/// for its one repo, an hour long.

const api = () => (process.env.GITHUB_API_URL || "https://api.github.com").replace(/\/$/, "");

/// What every machine token carries, from #1013's table. The app must hold
/// each of these, or GitHub refuses the whole request. No `workflows`: with it
/// a prompt-injected agent could push a workflow that reads the repo's secrets.
export const MACHINE_PERMISSIONS = {
  contents: "write",
  pull_requests: "write",
  issues: "write",
  checks: "read",
  statuses: "read",
  actions: "read",
  metadata: "read",
} as const;

export class GitHubError extends Error {
  // A plain field, not a parameter property, which Node's type stripping refuses.
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

/// The two values minting needs. Read per call, so a route never keeps a
/// value from build time.
export const appConfigured = () => Boolean(process.env.GITHUB_APP_ID && process.env.GITHUB_APP_PRIVATE_KEY);

const b64url = (s: string | Buffer) => Buffer.from(s).toString("base64url");

/// The PEM as written, or rebuilt where an env store flattened its newlines
/// to `\n` or to spaces, either of which OpenSSL refuses to decode.
export function readPem(text: string): string {
  const m = text.replace(/\\n/g, "\n").match(/(-----BEGIN [A-Z ]+-----)([\s\S]*?)(-----END [A-Z ]+-----)/);
  return m ? [m[1], ...m[2].split(/\s+/).filter(Boolean), m[3], ""].join("\n") : text;
}

/// The app's own JWT: ten minutes at most by GitHub's rule, backdated a minute
/// for clock drift as GitHub's docs advise.
function appJwt(): string {
  const now = Math.floor(Date.now() / 1000);
  const head = b64url(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const body = b64url(JSON.stringify({ iat: now - 60, exp: now + 540, iss: process.env.GITHUB_APP_ID }));
  const pem = readPem(process.env.GITHUB_APP_PRIVATE_KEY ?? "");
  const sig = createSign("RSA-SHA256").update(`${head}.${body}`).sign(pem);
  return `${head}.${body}.${b64url(sig)}`;
}

async function call<T>(method: string, path: string, auth: string, body?: unknown): Promise<T> {
  const res = await fetch(`${api()}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${auth}`,
      Accept: "application/vnd.github+json",
      "X-GitHub-Api-Version": "2022-11-28",
      "User-Agent": "dray-cloud",
      ...(body === undefined ? {} : { "Content-Type": "application/json" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: "no-store",
  }).catch((e: Error) => {
    throw new GitHubError(502, `GitHub out of reach: ${e.message}`);
  });
  const json = res.status === 204 ? {} : await res.json().catch(() => ({}));
  if (!res.ok) throw new GitHubError(res.status, json.message ?? res.statusText);
  return json as T;
}

const missing = (e: unknown) => e instanceof GitHubError && e.status === 404;

/// The installation covering `slug` (`owner/name`), or null where the app
/// isn't installed there.
export async function installationFor(slug: string): Promise<number | null> {
  try {
    return (await call<{ id: number }>("GET", `/repos/${slug}/installation`, appJwt())).id;
  } catch (e) {
    if (missing(e)) return null;
    throw e;
  }
}

export type Minted = { token: string; expiresAt: string };

/// An installation token for one repo. `repo` is a name at create, before its
/// id is known, and the id ever after, so a rename or a deleted-and-remade repo
/// of the same name never moves a machine onto another repo.
export async function mintToken(
  installation: number,
  repo: { id: number } | { name: string },
  permissions: Record<string, string> = MACHINE_PERMISSIONS,
): Promise<Minted> {
  const scope = "id" in repo ? { repository_ids: [repo.id] } : { repositories: [repo.name] };
  const res = await call<{ token: string; expires_at: string }>(
    "POST",
    `/app/installations/${installation}/access_tokens`,
    appJwt(),
    { ...scope, permissions },
  );
  return { token: res.token, expiresAt: res.expires_at };
}

/// Ends a token before its hour is up. Best effort: it dies on its own anyway.
export const revoke = (token: string) => call("DELETE", "/installation/token", token).catch(() => {});

/// A repo by name or by id, as `token` sees it.
export const repoInfo = (token: string, repo: string | number) =>
  call<{ id: number; full_name: string }>("GET", typeof repo === "number" ? `/repositories/${repo}` : `/repos/${repo}`, token);

/// Whether GitHub user `githubId` can push to `slug` today, asked with an
/// installation token on that repo. By id, since a login can be renamed.
export async function canPush(token: string, slug: string, githubId: number): Promise<{ login: string; push: boolean }> {
  const { login } = await call<{ login: string }>("GET", `/user/${githubId}`, token);
  try {
    const p = await call<{ permission?: string; user?: { permissions?: { push?: boolean } } | null }>(
      "GET",
      `/repos/${slug}/collaborators/${encodeURIComponent(login)}/permission`,
      token,
    );
    const push = p.user?.permissions?.push ?? (p.permission === "admin" || p.permission === "write");
    return { login, push };
  } catch (e) {
    if (missing(e)) return { login, push: false };
    throw e;
  }
}

/// An installation as Settings › Cloud shows it: the repos it covers, by
/// `owner/name` and at most a hundred, and GitHub's own page for picking them.
export async function installationView(installation: number): Promise<{ repos: string[]; url: string }> {
  const info = await call<{ html_url: string }>("GET", `/app/installations/${installation}`, appJwt());
  const { token } = await call<{ token: string }>("POST", `/app/installations/${installation}/access_tokens`, appJwt(), {
    permissions: { metadata: "read" },
  });
  try {
    const res = await call<{ repositories: { full_name: string }[] }>("GET", "/installation/repositories?per_page=100", token);
    return { repos: res.repositories.map((r) => r.full_name), url: info.html_url };
  } finally {
    void revoke(token);
  }
}

export type OwnerInstall = { installation: number; account: { id: number; login: string; type: "User" | "Organization" } };

/// The Dray GitHub App's install on a GitHub user or org by login, or null
/// where it isn't installed there.
export async function ownerInstallation(login: string): Promise<OwnerInstall | null> {
  for (const kind of ["orgs", "users"]) {
    try {
      const found = await call<{ id: number; account: { id: number; login: string; type: string } }>(
        "GET",
        `/${kind}/${encodeURIComponent(login)}/installation`,
        appJwt(),
      );
      const type = found.account.type === "Organization" ? "Organization" : "User";
      return { installation: found.id, account: { id: found.account.id, login: found.account.login, type } };
    } catch (e) {
      if (!missing(e)) throw e;
    }
  }
  return null;
}

/// Whether GitHub user `githubId` is an active admin of GitHub org `org`,
/// asked through the app's install there. By id, since a login can be
/// renamed. Needs the app's Members (read) permission; GitHub refuses the
/// token without it, which is thrown.
export async function isOrgAdmin(installation: number, org: string, githubId: number): Promise<boolean> {
  const { token } = await call<{ token: string }>("POST", `/app/installations/${installation}/access_tokens`, appJwt(), {
    permissions: { members: "read" },
  });
  try {
    const { login: username } = await call<{ login: string }>("GET", `/user/${githubId}`, token);
    const m = await call<{ state: string; role: string }>(
      "GET",
      `/orgs/${encodeURIComponent(org)}/memberships/${encodeURIComponent(username)}`,
      token,
    );
    return m.state === "active" && m.role === "admin";
  } catch (e) {
    if (missing(e)) return false;
    throw e;
  } finally {
    void revoke(token);
  }
}
