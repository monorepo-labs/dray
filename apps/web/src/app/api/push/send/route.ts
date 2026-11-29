import { relaySend } from "@/lib/pushSend";
import { callerOf, overLimit } from "@/lib/rate";

/// A Dray server sends one alert to one phone. The text passes straight
/// through to APNs or FCM and is never stored or logged. What each answer
/// means is on [`relaySend`].
///
/// 429 is the rate limit, per phone and per caller.
export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as Record<string, unknown> | null;
  const caller = callerOf(req);
  const answer = await relaySend(
    body,
    async (token) =>
      (await overLimit(`send:${caller}`, 120, 60)) ||
      (await overLimit(`phone:${token}`, 30, 60)) ||
      (await overLimit(`phone:${token}`, 300, 3600)),
  );
  return Response.json(answer.body, { status: answer.status });
}
