import { relayPhone } from "@/lib/pushSend";
import { callerOf, overLimit } from "@/lib/rate";

/// A Dray server asks which phone a handle reaches, sending nothing. It answers
/// an opaque id that only says two handles are one phone. Limited per caller,
/// like a send.
export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as Record<string, unknown> | null;
  if (await overLimit(`phone-id:${callerOf(req)}`, 120, 60)) return Response.json({ error: "slow_down" }, { status: 429 });
  const answer = relayPhone(body);
  return Response.json(answer.body, { status: answer.status });
}
