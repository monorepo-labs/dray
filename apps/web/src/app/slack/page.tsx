import type { Metadata } from "next";

import { Heading, Label } from "@/components/account/SignInParts";
import { SignInShell } from "@/components/account/SignInShell";
import type { Result } from "@/lib/slack/connect";

export const metadata: Metadata = { title: "Slack - Dray" };

const SAID: Record<Result, [label: string, heading: string]> = {
  added: ["Dray is in your workspace", "Invite @Dray to a channel, then mention it."],
  connected: ["Connected", "Go back to Slack and mention Dray again."],
  cancelled: ["Not connected", "You cancelled in Slack. Nothing was changed."],
  expired: ["Not connected", "That took too long or began in another browser. Try again."],
  failed: ["Not connected", "Slack didn't finish. Try again."],
  other_org: ["Not added", "Another Dray org already added this workspace."],
  whole_org: ["Not added", "Dray can be added to one workspace at a time, not a whole organization."],
  not_added: ["Not connected", "Dray isn't in that Slack workspace yet."],
};
const DONE = new Set(["added", "connected"]);

/// Where the browser lands after Slack.
export default async function SlackPage({ searchParams }: { searchParams: Promise<{ result?: string | string[] }> }) {
  const { result } = await searchParams;
  const known = typeof result === "string" && Object.hasOwn(SAID, result) ? (result as Result) : "failed";
  const [label, heading] = SAID[known];
  return (
    <SignInShell>
      <Label danger={!DONE.has(known)}>{label}</Label>
      <Heading>{heading}</Heading>
    </SignInShell>
  );
}
