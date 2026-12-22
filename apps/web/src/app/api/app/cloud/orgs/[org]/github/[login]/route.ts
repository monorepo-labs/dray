import { accountRoute } from "@/lib/cloud/account-routes";
import { unlinkGitHubOwner } from "@/lib/cloud/github-owners";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Drops a GitHub owner from the Dray org. Its install stays for other orgs.
export const DELETE = accountRoute(async (_req, userId, { org, login }) => ({
  removed: await unlinkGitHubOwner(userId, org, login),
}));
