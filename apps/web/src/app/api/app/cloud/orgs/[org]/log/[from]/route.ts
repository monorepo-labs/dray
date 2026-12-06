import { auditLog } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The log's next page, from the offset the last one answered. In the path,
/// since the app's `cloud_api` passes no query.
export const GET = accountRoute((_req, userId, { org, from }) => auditLog(userId, org, from));
