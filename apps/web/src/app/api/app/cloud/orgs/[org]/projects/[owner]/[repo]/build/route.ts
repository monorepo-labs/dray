import { cancelBuild, startBuild } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Records a build of the base; answers the project with it.
export const POST = accountRoute((_req, userId, { org, slug }) => startBuild(userId, org, slug));

/// Cancels the build in flight.
export const DELETE = accountRoute((_req, userId, { org, slug }) => cancelBuild(userId, org, slug));
