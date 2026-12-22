import { boatOAuthApp } from "@/lib/cloud/boat-account";
import { connectionRoute } from "@/lib/cloud/connection-routes";
import { listConnections, PROVIDERS } from "@/lib/cloud/connections";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The user's sandbox connections, never their credentials, and which
/// providers can be connected and how.
export const GET = connectionRoute<null>(async (_req, userId) =>
  Response.json({
    connections: await listConnections(userId),
    providers: PROVIDERS.map((id) => ({ id, apiKey: true, oauth: id === "boat" && !!boatOAuthApp() })),
  }),
);
