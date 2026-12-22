import { jsonOf, machineOf, OFF, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";

/// A linked machine says something in one of its own threads.
export async function POST(req: Request) {
  const on = slack(req);
  if (!on) return OFF();
  const id = await machineOf(req);
  if (!id) return Response.json({ error: "invalid_token" }, { status: 401 });
  const { status, body } = await on.app.post(id, await jsonOf(req));
  return Response.json(body, { status });
}
