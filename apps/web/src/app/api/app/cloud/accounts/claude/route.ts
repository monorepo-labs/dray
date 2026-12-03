import { removeClaude, saveClaude } from "@/lib/cloud/agent-login";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Saves the Claude token Dray's server got from `claude setup-token`: `{token}`.
export const PUT = accountRoute(async (req, userId) => saveClaude(userId, await req.json().catch(() => null)));

/// Signs Cloud out of Claude.
export const DELETE = accountRoute((_req, userId) => removeClaude(userId));
