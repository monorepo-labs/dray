import { finishConnect } from "@/lib/slack/connect";
import { OFF, signedIn, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";

/// Where Slack sends the browser back, saying who it is.
export async function GET(req: Request) {
  const on = slack(req);
  return on ? finishConnect(on.connect, req, await signedIn(req)) : OFF();
}
