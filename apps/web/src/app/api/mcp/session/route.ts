import { assistantSession, isService } from "@/lib/assistants";
import { bearer } from "@/lib/link";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// The MCP service asks who an assistant's token belongs to and which servers
/// it reaches now. Only the service may ask, with the secret the two share,
/// and it asks again every few seconds, so a change here bites at once.
export async function POST(req: Request) {
  if (!MCP_ORIGIN) return Response.json({ error: "not_found" }, { status: 404 });
  if (!isService(bearer(req))) return Response.json({ error: "forbidden" }, { status: 403 });
  const body = (await req.json().catch(() => null)) as { token?: unknown } | null;
  if (typeof body?.token !== "string") return Response.json({ error: "invalid_request" }, { status: 400 });
  const session = await assistantSession(body.token);
  return session ? Response.json(session) : Response.json({ error: "invalid_token" }, { status: 401 });
}
