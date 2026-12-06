import { claudeKeyRoute } from "@/lib/cloud/routes";

export const runtime = "nodejs";

/// A machine trades its grant for the Anthropic API key Claude runs on there.
export const POST = claudeKeyRoute;
