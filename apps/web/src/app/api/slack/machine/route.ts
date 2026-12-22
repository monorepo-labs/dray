import { jsonOf, machineOf, OFF, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";
export const maxDuration = 60;

const UNLINKED = () => Response.json({ error: "invalid_token" }, { status: 401 });

/// A linked machine says Slack is on there: its address, the key it will know
/// the site by, and what it has to choose from.
export async function POST(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const id = await machineOf(req);
  if (!id) return UNLINKED();
  return (await on.app.register(id, await jsonOf(req))) ? Response.json({}) : Response.json({ error: "malformed" }, { status: 400 });
}

/// Slack was turned off there.
export async function DELETE(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const id = await machineOf(req);
  if (!id) return UNLINKED();
  await on.app.forget(id);
  return new Response(null, { status: 204 });
}
