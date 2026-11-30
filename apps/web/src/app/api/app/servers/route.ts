import { bearer, userForAppToken } from "@/lib/link";
import { serversFor } from "@/lib/team";

/// Every server in the signed-in user's teams, with where to reach it. Never
/// a token: getting in takes a pass from `./[id]/pass`, checked by the server.
export async function GET(req: Request) {
  const token = bearer(req);
  const user = token ? await userForAppToken(token) : null;
  if (!user) return Response.json({ error: "invalid_token" }, { status: 401 });
  return Response.json({ servers: await serversFor(user.id) });
}
