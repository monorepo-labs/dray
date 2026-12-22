import { botsManage } from "@/lib/cloud/bots";
import { userRoute } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Dodo's portal for the Bots plan: cancel it, change the card.
export const POST = userRoute((req, _cloud, userId) => botsManage(userId, origin(req)));
