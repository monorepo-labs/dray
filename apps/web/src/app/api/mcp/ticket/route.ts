import { serverTicket } from "@/lib/assistants";
import { bearer, serverForToken } from "@/lib/link";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// A linked server asks for a ticket to hold its line to the MCP service
/// open. The service sees the ticket, never the credential. A 401 means the
/// server was unlinked; a 404 that this site runs no service.
export async function POST(req: Request) {
  if (!MCP_ORIGIN) return Response.json({ error: "not_found" }, { status: 404 });
  const token = bearer(req);
  const server = token ? await serverForToken(token, req) : null;
  if (!server) return Response.json({ error: "invalid_token" }, { status: 401 });
  return Response.json(await serverTicket(server.id));
}
