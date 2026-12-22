import { managesServers } from "@/lib/session";
import { access } from "@/lib/slack/access";
import { finishInstall } from "@/lib/slack/connect";
import { OFF, signedIn, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";

/// Where Slack sends the browser back once Dray is added.
export async function GET(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  return finishInstall(on.connect, req, userId, async (org) => {
    const role = userId && (await access.role(userId, org));
    return !!role && managesServers(role);
  });
}
