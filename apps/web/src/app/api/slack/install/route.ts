import { managesServers } from "@/lib/session";
import { access } from "@/lib/slack/access";
import { startInstall } from "@/lib/slack/connect";
import { OFF, signedIn, slack, toLogin } from "@/lib/slack/wire";

export const runtime = "nodejs";

/// Sends an org's owner or admin to Slack to add Dray to a workspace.
export async function GET(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  if (!userId) return toLogin(req);
  const org = new URL(req.url).searchParams.get("org") ?? "";
  const role = await access.role(userId, org);
  if (!role || !managesServers(role)) return Response.json({ error: "not_an_admin" }, { status: 403 });
  return startInstall(on.connect, userId, org);
}
