import { botsCheckout } from "@/lib/cloud/bots";
import { userRoute } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The Bots plan's checkout, for the app to open in a browser.
export const POST = userRoute((req, _cloud, userId) => botsCheckout(userId, origin(req)));
