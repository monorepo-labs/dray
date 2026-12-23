import { oauthProviderAuthServerMetadata } from "@better-auth/oauth-provider";

import { auth } from "@/lib/auth";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// How an assistant learns to sign in here (RFC 8414). The issuer is
/// `/api/auth`, so its own address ends in that; the bare one answers for a
/// client that drops the path. The plugin is only there with `MCP_ORIGIN`.
export function GET(req: Request) {
  if (!MCP_ORIGIN) return new Response(null, { status: 404 });
  return oauthProviderAuthServerMetadata(auth as Parameters<typeof oauthProviderAuthServerMetadata>[0])(req);
}
