import { botGithubTokenRoute } from "@/lib/cloud/routes";

export const runtime = "nodejs";

/// A bot's machine asks a token per repo here, with its own secret.
export const POST = botGithubTokenRoute;
