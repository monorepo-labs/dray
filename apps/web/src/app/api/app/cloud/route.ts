import { cloudAccount } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";
import { origin } from "@/lib/origin";
import { buildProvider, cloudFromEnv } from "@/lib/cloud/routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Every org of the signed-in user with its plan, credits, usage, GitHub
/// owners and Cloud projects: Settings › Cloud's first page.
export const GET = accountRoute(async (req, userId) => {
  // A provider out of reach costs the size list its say, never the page.
  const offered = (await cloudFromEnv()?.provider.sizes?.().catch(() => null)) ?? null;
  return cloudAccount(userId, origin(req), buildProvider(), offered);
});
