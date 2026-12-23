"use client";

import { useState, useTransition } from "react";

import { answerDevice, answerSignIn } from "@/app/connect/assistant-actions";
import type { Servers } from "@/lib/assistants";
import { authClient } from "@/lib/auth-client";

import { ERROR, H1, LABEL, LEAD, MUTED, PRIMARY, ROWS, SECONDARY } from "./styles";

/// Says which servers show here and how to get one to.
export const MISSING_SERVER = "/docs/reference/missing-server";

type Props = {
  client: string;
  email: string;
  servers: { id: string; name: string; org: string }[];
  chosen: Servers;
  /// Whether the assistant asked for more than reading.
  offersFull: boolean;
} & ({ query: string; returnsTo: string } | { code: string });

/// The Allow step of an assistant's sign-in. Plain on purpose: the screen
/// itself is being drawn, and this one says only what must be said.
export function AssistantApprove(props: Props) {
  const { client, email, servers, offersFull } = props;
  const [readOnly, setReadOnly] = useState(!offersFull);
  const [chosen, setChosen] = useState(props.chosen);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<"allowed" | "denied" | "leaving" | null>(null);
  const [pending, start] = useTransition();

  const answer = (allow: boolean) =>
    start(async () => {
      if ("code" in props) {
        const refused = await answerDevice(props.code, allow, { readOnly, servers: chosen });
        return refused ? setError(refused.error) : setDone(allow ? "allowed" : "denied");
      }
      const to = await answerSignIn(props.query, allow, { readOnly, servers: chosen });
      if ("error" in to) return setError(to.error);
      setDone("leaving");
      window.location.assign(to.url);
    });

  if (done === "allowed" || done === "denied")
    return (
      <>
        <h1 className={H1}>{done === "allowed" ? `${client} is connected.` : "Not connected."}</h1>
        <p className={LEAD}>You can close this page.</p>
      </>
    );

  const row = "flex items-center gap-4 px-4 py-3";
  const facts: [string, string][] = [
    ["Account", email],
    "code" in props ? ["Code", props.code] : ["Returns to", props.returnsTo],
  ];
  return (
    <>
      <h1 className={H1}>Connect {client} to Dray.</h1>
      <p className={LEAD}>
        {"code" in props
          ? "Allow only if your assistant shows this same code. If not, close this page."
          : "Allow only a connection you started yourself."}
      </p>

      <dl className={`mt-10 ${ROWS}`}>
        {facts.map(([label, value]) => (
          <div key={label} className={row}>
            <dt className={`w-24 shrink-0 ${LABEL}`}>{label}</dt>
            <dd className="min-w-0 truncate text-[15px]">{value}</dd>
          </div>
        ))}
      </dl>

      <fieldset className="mt-8">
        <legend className={`mb-3 ${LABEL}`}>Servers</legend>
        <label className="flex items-center gap-3 py-1 text-[15px]">
          <input type="radio" name="servers" checked={chosen === "any"} onChange={() => setChosen("any")} />
          Any of my servers
        </label>
        <label className="flex items-center gap-3 py-1 text-[15px]">
          <input type="radio" name="servers" checked={chosen !== "any"} onChange={() => setChosen(servers.map((s) => s.id))} />
          Only selected servers
        </label>
        {servers.map((s) => (
          <label key={s.id} className="ml-6 flex items-center gap-3 py-1 text-[15px]">
            <input
              type="checkbox"
              disabled={chosen === "any"}
              checked={chosen === "any" || chosen.includes(s.id)}
              onChange={(e) =>
                chosen !== "any" && setChosen(e.target.checked ? [...chosen, s.id] : chosen.filter((id) => id !== s.id))
              }
            />
            {s.name} <span className={MUTED}>in {s.org}</span>
          </label>
        ))}
        {servers.length === 0 && <p className={`mt-2 text-[13px] ${MUTED}`}>You have no servers yet.</p>}
        <a href={MISSING_SERVER} target="_blank" rel="noreferrer" className={`mt-2 inline-block text-[13px] underline ${MUTED}`}>
          {servers.length === 0 ? "How to add a server" : "Don't see a server?"}
        </a>
      </fieldset>

      <label className="mt-8 flex items-center gap-3 text-[15px]">
        <input type="checkbox" checked={readOnly} disabled={!offersFull} onChange={(e) => setReadOnly(e.target.checked)} />
        Read only
      </label>

      <div className="mt-8 flex gap-2">
        <button type="button" disabled={pending || done !== null} className={PRIMARY} onClick={() => answer(true)}>
          Allow
        </button>
        <button type="button" disabled={pending || done !== null} className={SECONDARY} onClick={() => answer(false)}>
          Cancel
        </button>
        <button
          type="button"
          disabled={pending || done !== null}
          className={SECONDARY}
          onClick={async () => {
            await authClient.signOut();
            window.location.reload();
          }}
        >
          Use another account
        </button>
      </div>
      {error && <p className={`mt-3 ${ERROR}`}>{error}</p>}
    </>
  );
}
