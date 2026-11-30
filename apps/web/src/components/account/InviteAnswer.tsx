"use client";

import { useState, useTransition } from "react";

import { acceptInvite, declineInvite } from "@/app/invite/[id]/actions";

import { BlueCard, Card, Cards, CloseIcon, Heading, Label, OrgIcon, ServerIcon } from "./SignInParts";

/// Accept or Decline on an invite addressed to the signed-in account.
export function InviteAnswer({
  id,
  orgName,
  inviter,
  role,
}: {
  id: string;
  orgName: string;
  inviter: string | null;
  role: string;
}) {
  const [outcome, setOutcome] = useState<{ slug: string } | "declined" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  if (outcome === "declined")
    return (
      <>
        <Label>Declined</Label>
        <Heading>You won&apos;t join {orgName}. You can close this tab.</Heading>
      </>
    );
  if (outcome)
    return (
      <>
        <Label>Joined</Label>
        <Heading>
          You&apos;re in {orgName}. Its servers show up in your Dray apps within a minute, under Settings → Servers.
        </Heading>
        <Cards>
          <Card icon={<ServerIcon />} label="View its servers" corner href={`/app/${outcome.slug}/servers`} />
        </Cards>
      </>
    );

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        setError(null);
        start(async () => {
          const answer = await acceptInvite(id);
          if ("error" in answer) setError(answer.error);
          else setOutcome(answer);
        });
      }}
    >
      {error ? <Label danger>{error.replace(/\.\s*$/, "")}</Label> : <Label>Join a team</Label>}
      <Heading>
        {inviter ?? "Someone"} invited you to {orgName} as {role}.
      </Heading>
      <Cards>
        <Card icon={<OrgIcon />} label={orgName} detail="You'll use its servers from your own Dray apps" />
        <BlueCard label="Accept" busy={pending} />
        <Card
          icon={<CloseIcon />}
          label="Decline"
          disabled={pending}
          onClick={() =>
            start(async () => {
              const problem = await declineInvite(id);
              if (problem) setError(problem);
              else setOutcome("declined");
            })
          }
        />
      </Cards>
    </form>
  );
}
