import { jsonOf, OFF, signedIn, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";

const SIGNED_OUT = () => Response.json({ error: "signed_out" }, { status: 401 });

/// `?team=` and, for one channel's too, `&channel=`.
export async function GET(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  if (!userId) return SIGNED_OUT();
  const params = new URL(req.url).searchParams;
  const found = await on.app.defaults(userId, params.get("team") ?? "", params.get("channel") ?? undefined);
  return found ? Response.json(found) : Response.json({ error: "not_connected" }, { status: 404 });
}

/// `{team, channel?, shared, picks}`: one default, set whole.
export async function PUT(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const userId = await signedIn(req);
  if (!userId) return SIGNED_OUT();
  const { team, channel, shared, picks } = await jsonOf(req);
  const status = await on.app.setDefaults(userId, String(team ?? ""), typeof channel === "string" ? channel : undefined, shared === true, picks);
  return Response.json({}, { status });
}
