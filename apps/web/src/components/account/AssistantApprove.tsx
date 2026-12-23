"use client";

import { useState, useTransition } from "react";

import { answerDevice, answerSignIn } from "@/app/connect/assistant-actions";
import type { Servers } from "@/lib/assistants";

import { BLUE, CARD, Column, ConnectExpired, GRAY, markOf, Said, type Server, ServerAccess, ServerDocs, SMALL, Tick } from "./ConnectParts";
import { ServerIcon } from "./SignInParts";

type Props = {
  client: string;
  email: string;
  servers: Server[];
  chosen: Servers;
  /// Whether the assistant asked for more than reading.
  offersFull: boolean;
} & ({ query: string; returnsTo: string } | { code: string });

/// Who is asking, what to check, which servers. With no code to compare, the
/// address it sends the reader back to is what tells a stranger's request apart.
export function AssistantApprove(props: Props) {
  const { client, email, servers, offersFull } = props;
  const [access, setAccess] = useState(props.chosen);
  const [readOnly, setReadOnly] = useState(!offersFull);
  const [done, setDone] = useState<"allowed" | "denied" | "expired" | "leaving" | null>(null);
  const [pending, start] = useTransition();

  const answer = (allow: boolean) =>
    start(async () => {
      const picked = { readOnly, servers: access };
      const said =
        "code" in props ? await answerDevice(props.code, allow, picked) : await answerSignIn(props.query, allow, picked);
      if (said && "error" in said) return said.error === "signed_out" ? window.location.reload() : setDone("expired");
      if (!said) return setDone(allow ? "allowed" : "denied");
      window.location.assign(said.url);
      // An app's own address opens the app and leaves this page standing.
      const leaves = said.url.startsWith("http");
      setDone(leaves ? "leaving" : allow ? "allowed" : "denied");
    });

  if (done === "allowed") return <Said ok title={`${client} is connected`}>You can close this page.</Said>;
  if (done === "denied") return <Said title={`${client} isn't connected`}>You can close this page.</Said>;
  if (done === "expired") return <ConnectExpired />;
  if (servers.length === 0)
    return (
      <Said account={email} icon={<ServerIcon />} title="You have no servers yet">
        <ServerDocs>How to add a server</ServerDocs>
      </Said>
    );

  const Mark = markOf(client);
  const code = "code" in props;
  const busy = pending || done !== null;
  return (
    <Column icon={Mark && <Mark className="size-9 shrink-0" />} title={`Connect ${client}?`}>
      <form
        className="mt-8"
        onSubmit={(e) => {
          e.preventDefault();
          answer(true);
        }}
      >
        <div className="flex flex-col gap-[2px]">
          <div className={`flex flex-col gap-2 px-6 py-5 ${CARD}`}>
            <p className={SMALL}>{code ? `Check that ${client} shows this code` : "Sends you back to"}</p>
            <p className={code ? "text-[32px] leading-9 tracking-[0.06em] tabular-nums" : "text-[20px] leading-7 break-all"}>
              {code ? props.code : props.returnsTo}
            </p>
          </div>
          <div className={`pt-5 ${access === "any" ? "pb-6" : "pb-4"} ${CARD}`}>
            <p aria-hidden className={`px-6 pb-3 ${SMALL}`}>
              Servers it can use
            </p>
            <ServerAccess servers={servers} value={access} onChange={setAccess} />
          </div>
          <div className="grid grid-cols-2 gap-[2px]">
            <button type="button" disabled={busy} className={GRAY} onClick={() => answer(false)}>
              Cancel
            </button>
            <button type="submit" disabled={busy || access.length === 0} className={BLUE}>
              {readOnly ? "Allow read only" : "Allow"}
            </button>
          </div>
        </div>
        <label
          className={`mt-5 flex w-fit items-center gap-2 transition-colors ${offersFull ? "cursor-pointer hover:text-white light:hover:text-black" : ""} ${SMALL}`}
        >
          <input
            type="checkbox"
            checked={readOnly}
            disabled={!offersFull}
            onChange={() => setReadOnly(!readOnly)}
            className="peer sr-only"
          />
          <Tick on={readOnly} small />
          Read only
        </label>
      </form>
    </Column>
  );
}
