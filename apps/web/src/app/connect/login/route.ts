import { MCP_ORIGIN } from "@/lib/mcp-oauth";
import { origin } from "@/lib/origin";

/// What the sign-in plugin adds to the request it signs for its own pages.
const ADDED = /^(sig|exp|ba_.*)$/;

/// Where an assistant's sign-in goes when nobody is signed in here: the
/// ordinary sign-in page, then back to the start of the same request. What
/// comes back is the assistant's own request, so nothing is trusted from it.
export function GET(req: Request) {
  if (!MCP_ORIGIN) return new Response(null, { status: 404 });
  const params = new URLSearchParams(new URL(req.url).search);
  for (const key of [...params.keys()]) if (ADDED.test(key)) params.delete(key);
  const back = `/api/auth/oauth2/authorize?${params}`;
  return Response.redirect(`${origin(req)}/login?next=${encodeURIComponent(back)}`, 302);
}
