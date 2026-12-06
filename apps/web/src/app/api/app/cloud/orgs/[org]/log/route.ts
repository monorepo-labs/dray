import { auditLog } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The org's Cloud log, newest first: its owners and admins alone.
export const GET = accountRoute((_req, userId, { org }) => auditLog(userId, org, ""));
