import { bearer, userForAppToken } from "@/lib/link";
import { invitesFor, teamsOf } from "@/lib/team";

/// The signed-in user's teams and the invites waiting for them. An invite is
/// accepted on the site (`/invite/<id>`), which checks it is theirs.
export async function GET(req: Request) {
  const token = bearer(req);
  const user = token ? await userForAppToken(token) : null;
  if (!user) return Response.json({ error: "invalid_token" }, { status: 401 });
  const [teams, invites] = await Promise.all([teamsOf(user.id), invitesFor(user.email)]);
  return Response.json({ teams, invites });
}
