import { after } from "next/server";

import { slackInteractions } from "@/lib/slack/http";
import { OFF, slack } from "@/lib/slack/wire";

export const runtime = "nodejs";
export const maxDuration = 60;

/// Where Slack posts a press on one of Dray's buttons, and a sent reply form.
export async function POST(req: Request) {
  const door = slack(req);
  return door ? slackInteractions(req, door, after) : OFF();
}
