import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { appConfigured, canPush, GitHubError, installationFor, mintToken, repoInfo, revoke } from "./github-app.ts";

/// Repo access for Dray Cloud machines (#1792). At create a machine is bound
/// to one user and one repo, and gets a signed grant naming both; afterwards it
/// trades that grant for an hour-long installation token on that repo alone.
/// Nothing here knows the machine provider: whether a machine still lives is
/// asked of the caller, by the grant's nonce.

/// `owner/name` as GitHub spells them. The slug lands in a URL path and the
/// name in a token request, so nothing else gets through.
const SLUG = /^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+$/;
export const isSlug = (s: unknown): s is string =>
  typeof s === "string" && s.length <= 140 && SLUG.test(s) && !/\/\.\.?$/.test(s);

/// What a grant says. `r` is the repo's GitHub id, which every mint goes by;
/// `s`, its name at create, is only for messages. `g` is the GitHub account
/// the user had linked then, checked again on every mint. `n` names the
/// machine to the provider, so a deleted machine's grant stops working.
export type Grant = { v: 1; u: string; g: number; i: number; r: number; s: string; n: string };

const PREFIX = "dgg1";

/// The repo is refused for a reason the user can fix, worded for them.
export class RepoRefused extends Error {}

function signGrant(grant: Grant, key: string) {
  const body = Buffer.from(JSON.stringify(grant)).toString("base64url");
  const mac = createHmac("sha256", key).update(`${PREFIX}.${body}`).digest("base64url");
  return `${PREFIX}.${body}.${mac}`;
}

/// The grant a machine presents, or null for anything not signed with `key`.
export function readGrant(text: string, key: string): Grant | null {
  const [prefix, body, mac] = text.split(".");
  if (prefix !== PREFIX || !body || !mac) return null;
  const want = createHmac("sha256", key).update(`${PREFIX}.${body}`).digest();
  const got = Buffer.from(mac, "base64url");
  if (got.length !== want.length || !timingSafeEqual(got, want)) return null;
  let g: Grant;
  try {
    g = JSON.parse(Buffer.from(body, "base64url").toString());
  } catch {
    return null;
  }
  const int = (n: unknown) => Number.isSafeInteger(n) && (n as number) > 0;
  return g?.v === 1 && typeof g.u === "string" && int(g.g) && int(g.i) && int(g.r) && isSlug(g.s) && typeof g.n === "string"
    ? g
    : null;
}

/// The GitHub accounts `userId` has linked to Dray, oldest first. Better
/// Auth's own `account` rows, from GitHub sign-in or a linked account.
export async function linkedGitHub(userId: string): Promise<number[]> {
  // Loaded here, so the plane's tests run without Postgres until a repo binds.
  const { pool } = await import("../db.ts");
  const { rows } = await pool.query<{ accountId: string }>(
    `select "accountId" from "account" where "userId" = $1 and "providerId" = 'github' order by "createdAt"`,
    [userId],
  );
  return rows.map((r) => Number(r.accountId)).filter((id) => Number.isSafeInteger(id) && id > 0);
}

/// Checks `userId` may run `slug` on Cloud and makes the machine's grant.
/// The answer's `nonce` must be put on the machine where `alive` can find it.
export async function bind(userId: string, slug: string, key: string) {
  const { githubId, installation, repo, login } = await pushAccess(userId, slug);
  const nonce = randomBytes(12).toString("hex");
  const grant: Grant = { v: 1, u: userId, g: githubId, i: installation, r: repo.id, s: repo.full_name, n: nonce };
  return {
    nonce,
    grant: signGrant(grant, key),
    // Commits on the machine are the user's; pushes and PRs are the app's.
    author: { name: login, email: `${githubId}+${login}@users.noreply.github.com` },
  };
}

/// The Dray GitHub App's installation on `slug` and the repo, where the
/// GitHub account `userId` linked can push to it. Throws `RepoRefused`, worded
/// for the reader, otherwise.
export async function pushAccess(userId: string, slug: string) {
  if (!appConfigured()) throw new Error("pushAccess called with no GitHub App configured");
  const [githubId] = await linkedGitHub(userId);
  if (!githubId) throw new RepoRefused("Link GitHub to your Dray account on drayhq.com to run tasks on Cloud.");
  const notInstalled = new RepoRefused(`The Dray GitHub App isn't installed on ${slug}. Install it on drayhq.com.`);
  const installation = await installationFor(slug);
  if (installation === null) throw notInstalled;
  // Metadata alone: this token only reads the repo's id and who may push.
  // Refused where the app is on the account but this repo isn't picked.
  const look = await mintToken(installation, { name: slug.split("/")[1] }, { metadata: "read" }).catch((e) => {
    throw e instanceof GitHubError && (e.status === 404 || e.status === 422) ? notInstalled : e;
  });
  try {
    const repo = await repoInfo(look.token, slug);
    const { login, push } = await canPush(look.token, repo.full_name, githubId);
    if (!push) throw new RepoRefused(`${login} can't push to ${repo.full_name}.`);
    return { githubId, installation, repo, login };
  } finally {
    await revoke(look.token);
  }
}

/// An hour-long token for the grant's one repo. Checked afresh each time, so
/// a deleted machine, an unlinked GitHub account, lost push access or an app
/// taken off the repo all stop the next mint.
export async function mint(grant: Grant, alive: (nonce: string) => Promise<boolean>) {
  if (!(await alive(grant.n))) throw new RepoRefused("This machine is no longer part of Dray Cloud.");
  if (!(await linkedGitHub(grant.u)).includes(grant.g)) {
    throw new RepoRefused("The GitHub account this machine was started with is no longer linked to Dray.");
  }
  let minted;
  try {
    minted = await mintToken(grant.i, { id: grant.r });
  } catch (e) {
    // The installation is gone, or no longer covers the repo.
    if (e instanceof GitHubError && (e.status === 404 || e.status === 422)) {
      throw new RepoRefused(`The Dray GitHub App no longer reaches ${grant.s}. Install it again on drayhq.com.`);
    }
    throw e;
  }
  try {
    const repo = await repoInfo(minted.token, grant.r);
    const { login, push } = await canPush(minted.token, repo.full_name, grant.g);
    if (!push) throw new RepoRefused(`${login} can no longer push to ${repo.full_name}.`);
    return { token: minted.token, expiresAt: Math.floor(Date.parse(minted.expiresAt) / 1000), repo: repo.full_name };
  } catch (e) {
    await revoke(minted.token);
    throw e;
  }
}
