import { bearer, serverForToken } from "@/lib/link";
import { mayConnect, personFor } from "@/lib/mcp";

/// A server asks whether someone who signed an assistant in may still use it.
/// It asks on every MCP call, so taking someone off the allow list, or out of
/// the org, cuts their assistants off at once. A 401 means the server itself
/// was unlinked.
///
/// With no `userId` the question is about whoever linked the server, the
/// person a pairing code made on the machine itself belongs to.
export async function POST(req: Request) {
  const token = bearer(req);
  const server = token ? await serverForToken(token) : null;
  if (!server) return Response.json({ error: "invalid_token" }, { status: 401 });
  const body = (await req.json().catch(() => null)) as { userId?: unknown } | null;
  const asked = body?.userId ?? null;
  if (!body || (asked !== null && typeof asked !== "string"))
    return Response.json({ error: "invalid_request" }, { status: 400 });
  const user = await personFor(server.id, asked);
  // Named only once known to be on the list, or a server could read any
  // account's email by its id.
  if (!user || !(await mayConnect(server.id, user.id))) return Response.json({ allowed: false, user: null });
  return Response.json({ allowed: true, user });
}
