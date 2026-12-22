import { connectionRoute } from "@/lib/cloud/connection-routes";
import { testConnection } from "@/lib/cloud/connections";

export const runtime = "nodejs";

/// Asks the provider whether the saved credential still works. A refusal
/// answers the provider's reason and keeps the connection.
export const POST = connectionRoute(
  async (_req, userId, provider) => {
    const connection = await testConnection(userId, provider);
    return connection ? Response.json({ ok: true, connection }) : Response.json({ error: "not_found" }, { status: 404 });
  },
  { checks: true },
);
