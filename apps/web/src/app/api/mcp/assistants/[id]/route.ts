import { pickServers, signOutAssistant } from "@/lib/assistants";
import { bearer, userForAppToken } from "@/lib/link";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

type Params = { params: Promise<{ id: string }> };

const refuse = (error: string, status: number) => Response.json({ error }, { status });

async function reader(req: Request) {
  const token = bearer(req);
  return token ? await userForAppToken(token) : null;
}

/// The app changes which servers one of the account's assistants reaches.
/// `servers` is "any", or the whole list of the ones ticked.
export async function PATCH(req: Request, { params }: Params) {
  if (!MCP_ORIGIN) return refuse("not_found", 404);
  const user = await reader(req);
  if (!user) return refuse("invalid_token", 401);
  const body = (await req.json().catch(() => null)) as { servers?: unknown } | null;
  const servers = body?.servers;
  if (servers !== "any" && !(Array.isArray(servers) && servers.every((s) => typeof s === "string"))) return refuse("invalid_request", 400);
  return (await pickServers(user.id, (await params).id, servers)) ? new Response(null, { status: 204 }) : refuse("not_found", 404);
}

/// The app signs one of the account's assistants out.
export async function DELETE(req: Request, { params }: Params) {
  if (!MCP_ORIGIN) return refuse("not_found", 404);
  const user = await reader(req);
  if (!user) return refuse("invalid_token", 401);
  return (await signOutAssistant(user.id, (await params).id)) ? new Response(null, { status: 204 }) : refuse("not_found", 404);
}
