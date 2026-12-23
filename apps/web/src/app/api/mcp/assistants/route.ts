import { assistantsOf, serversFor } from "@/lib/assistants";
import { bearer, userForAppToken } from "@/lib/link";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// For the app: the address assistants connect to, the ones signed in as this
/// account with the servers picked for each, and every server there is to pick.
export async function GET(req: Request) {
  if (!MCP_ORIGIN) return Response.json({ error: "not_found" }, { status: 404 });
  const token = bearer(req);
  const user = token ? await userForAppToken(token) : null;
  if (!user) return Response.json({ error: "invalid_token" }, { status: 401 });
  const [assistants, servers] = await Promise.all([assistantsOf(user.id), serversFor(user.id)]);
  return Response.json({
    url: `${MCP_ORIGIN}/mcp`,
    assistants,
    servers: servers.map(({ id, name, org }) => ({ id, name, org })),
  });
}
