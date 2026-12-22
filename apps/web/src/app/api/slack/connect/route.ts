import { startConnect } from "@/lib/slack/connect";
import { OFF, signedIn, slack, toLogin } from "@/lib/slack/wire";

export const runtime = "nodejs";

/// Connects the signed-in person to whoever they are in Slack, by asking Slack.
export async function GET(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  return userId ? startConnect(on.connect, userId, new URL(req.url).searchParams.get("team")) : toLogin(req);
}

export async function DELETE(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  if (!userId) return Response.json({ error: "signed_out" }, { status: 401 });
  await on.connect.store.dropPerson(new URL(req.url).searchParams.get("team") ?? "", userId);
  return new Response(null, { status: 204 });
}
