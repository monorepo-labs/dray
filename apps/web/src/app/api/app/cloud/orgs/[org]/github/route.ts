import { accountRoute } from "@/lib/cloud/account-routes";
import { linkGitHubOwner } from "@/lib/cloud/github-owners";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// `{login}`: links that GitHub user or org to the Dray org, once the caller
/// proves they own it or administer it on GitHub.
export const POST = accountRoute(async (req, userId, { org }) => {
  const body = await req.json().catch(() => null);
  return linkGitHubOwner(userId, org, body?.login);
});
