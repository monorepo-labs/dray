import { connectionRoute } from "@/lib/cloud/connection-routes";
import { connectWithKey, removeConnection, setOrg } from "@/lib/cloud/connections";

export const runtime = "nodejs";

/// `{apiKey, org?}` checks the key against the provider and saves it in place
/// of any connection there; `{org}` alone moves the saved one to another org.
/// Answers the connection, never the key.
export const PUT = connectionRoute(
  async (req, userId, provider) => {
    const body = await req.json().catch(() => null);
    if (body?.apiKey !== undefined) {
      return Response.json({ connection: await connectWithKey(userId, provider, body.apiKey, body.org) });
    }
    if (body?.org === undefined) return Response.json({ error: "invalid_body" }, { status: 400 });
    const connection = await setOrg(userId, provider, body.org);
    return connection ? Response.json({ connection }) : Response.json({ error: "not_found" }, { status: 404 });
  },
  { checks: true },
);

export const DELETE = connectionRoute(async (_req, userId, provider) =>
  (await removeConnection(userId, provider))
    ? new Response(null, { status: 204 })
    : Response.json({ error: "not_found" }, { status: 404 }),
);
