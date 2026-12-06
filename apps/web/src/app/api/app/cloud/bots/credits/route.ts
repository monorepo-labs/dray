import { botsCredits } from "@/lib/cloud/bots";
import { userRoute } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// A checkout for more bot hours: `{dollars}` of credit.
export const POST = userRoute(async (req, _cloud, userId) => botsCredits(userId, origin(req), await req.json().catch(() => null)));
