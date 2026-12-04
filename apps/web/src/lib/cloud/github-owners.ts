import { pool } from "../db.ts";
import { appConfigured, GitHubError, isOrgAdmin, ownerInstallation } from "./github-app.ts";
import { linkedGitHub, RepoRefused } from "./github.ts";
import { ProviderError } from "./provider.ts";

/// Which GitHub owners a Dray org holds (#1810), the one writer of
/// `org_github_account`. A repo under a held owner runs its Cloud tasks in
/// that org, so linking one is proved per org: the user is an owner or admin
/// of the Dray org, and on GitHub either is the account or administers that
/// org. The app's install is kept once per owner in `github_installation`,
/// never copied onto each org that holds it. Plain Node, so tests load it.

const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const refused = (status: number, code: string, message: string) => new ProviderError(status, code, message);

/// Throws unless `userId` may change what `orgId` holds.
async function orgAdmin(userId: string, orgId: string) {
  const { rows } = await pool.query<{ role: string }>(
    `select role from member where "userId" = $1 and "organizationId" = $2`,
    [userId, orgId],
  );
  if (!rows[0]) throw refused(404, "not_found", "No such organization.");
  const roles = rows[0].role.split(",").map((r) => r.trim());
  if (!roles.includes("owner") && !roles.includes("admin")) {
    throw refused(403, "not_admin", "Only an owner or admin of the organization can link GitHub accounts.");
  }
}

/// Links GitHub owner `login` to the Dray org, once proved. Linking again
/// moves who proved it and when, and keeps the install current.
export async function linkGitHubOwner(userId: string, orgId: string, rawLogin: unknown) {
  const login = typeof rawLogin === "string" ? rawLogin.trim() : "";
  if (!LOGIN.test(login)) throw refused(400, "invalid_login", "That isn't a GitHub user or organization.");
  await orgAdmin(userId, orgId);
  if (!appConfigured()) throw refused(409, "no_github_app", "The Dray GitHub App isn't set up here.");
  const owner = await ownerInstallation(login);
  if (!owner) throw new RepoRefused(`The Dray GitHub App isn't installed on ${login}. Install it on drayhq.com.`);

  const mine = await linkedGitHub(userId);
  if (!mine.length) throw new RepoRefused("Link GitHub to your Dray account on drayhq.com first.");
  const proved =
    owner.account.type === "User"
      ? mine.includes(owner.account.id)
      : await anyAdmin(owner.installation, owner.account.login, mine);
  if (!proved) {
    throw new RepoRefused(
      owner.account.type === "User"
        ? `${owner.account.login} isn't your GitHub account.`
        : `You aren't an admin of ${owner.account.login} on GitHub.`,
    );
  }

  const client = await pool.connect();
  try {
    await client.query("begin");
    // An install replaced on GitHub (uninstalled, installed again) frees its
    // old id; drop any row still naming the new one under another owner.
    await client.query(`delete from github_installation where "installationId" = $1 and "githubAccountId" <> $2`, [
      owner.installation,
      owner.account.id,
    ]);
    await client.query(
      `insert into github_installation (id, "githubAccountId", login, "installationId", "createdAt", "updatedAt")
       values ($1, $2, $3, $4, now(), now())
       on conflict ("githubAccountId") do update set login = excluded.login, "installationId" = excluded."installationId", "updatedAt" = now()`,
      [crypto.randomUUID(), owner.account.id, owner.account.login, owner.installation],
    );
    await client.query(
      `insert into org_github_account (id, "organizationId", "githubAccountId", login, "verifiedBy", "verifiedAt", "createdAt")
       values ($1, $2, $3, $4, $5, now(), now())
       on conflict ("organizationId", "githubAccountId") do update set login = excluded.login, "verifiedBy" = excluded."verifiedBy", "verifiedAt" = now()`,
      [crypto.randomUUID(), orgId, owner.account.id, owner.account.login, userId],
    );
    await client.query("commit");
  } catch (e) {
    await client.query("rollback").catch(() => {});
    throw e;
  } finally {
    client.release();
  }
  return { login: owner.account.login, type: owner.account.type };
}

/// Whether any of the user's linked GitHub accounts administers `org`.
async function anyAdmin(installation: number, org: string, githubIds: number[]): Promise<boolean> {
  for (const id of githubIds) {
    try {
      if (await isOrgAdmin(installation, org, id)) return true;
    } catch (e) {
      // The app without Members (read) can't answer: say so rather than "no".
      if (e instanceof GitHubError && (e.status === 403 || e.status === 422)) {
        throw refused(409, "github_members_permission", "The Dray GitHub App needs Members (read) access to check organization admins.");
      }
      throw e;
    }
  }
  return false;
}

/// Drops a GitHub owner from the Dray org. The install stays: other orgs
/// may hold the same owner.
export async function unlinkGitHubOwner(userId: string, orgId: string, login: string): Promise<boolean> {
  await orgAdmin(userId, orgId);
  const { rowCount } = await pool.query(`delete from org_github_account where "organizationId" = $1 and lower(login) = lower($2)`, [
    orgId,
    login,
  ]);
  return Boolean(rowCount);
}
