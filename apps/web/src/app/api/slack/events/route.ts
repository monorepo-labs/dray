import { after } from "next/server";

import { slackEvents } from "@/lib/slack/http";
import { OFF, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";
export const maxDuration = 60;

/// Where Slack posts a mention of Dray.
export async function POST(req: Request) {
  const door = slack(req);
  return door ? slackEvents(req, door, after) : OFF();
}
