import { botsAccount } from "@/lib/cloud/bots";
import { userRoute } from "@/lib/cloud/routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The signed-in user's Cloud for bots: plan, hours and their machine.
export const GET = userRoute((_req, _cloud, userId) => botsAccount(userId));
