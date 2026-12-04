import { claudeTokenRoute } from "@/lib/cloud/routes";

export const runtime = "nodejs";

/// A machine trades its grant for its user's Claude token.
export const POST = claudeTokenRoute;
