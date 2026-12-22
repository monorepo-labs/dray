import { revealEnv } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The env values, opened: the setup page's eye.
export const GET = accountRoute((_req, userId, { org, slug, via }) => revealEnv(userId, org, slug, via));
