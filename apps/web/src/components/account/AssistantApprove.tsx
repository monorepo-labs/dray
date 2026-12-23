"use client";

import { useState, useTransition } from "react";

import { answerDevice, answerSignIn } from "@/app/connect/assistant-actions";
import { authClient } from "@/lib/auth-client";

import { ERROR, H1, LABEL, LEAD, MUTED, PRIMARY, ROWS, SECONDARY } from "./styles";

type Props = {
  client: string;
  email: string;
  servers: { id: string; name: string; org: string; picked: boolean }[];
  /// Whether the assistant asked for more than reading.
  offersFull: boolean;
} & ({ query: string; returnsTo: string } | { code: string });

/// The Allow step of an assistant's sign-in. Plain on purpose: the screen
/// itself is being drawn, and this one says only what must be said.
export function AssistantApprove(props: Props) {
  const { client, email, servers, offersFull } = props;
  const [readOnly, setReadOnly] = useState(!offersFull);
  const [picked, setPicked] = useState(() => servers.filter((s) => s.picked).map((s) => s.id));
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<"allowed" | "denied" | "leaving" | null>(null);
  const [pending, start] = useTransition();

  const answer = (allow: boolean) =>
    start(async () => {
      if ("code" in props) {
        const refused = await answerDevice(props.code, allow, { readOnly, servers: picked });
        return refused ? setError(refused.error) : setDone(allow ? "allowed" : "denied");
      }
      const to = await answerSignIn(props.query, allow, { readOnly, servers: picked });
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
        {servers.length === 0 && <p className="text-[15px]">None yet</p>}
        {servers.map((s) => (
          <label key={s.id} className="flex items-center gap-3 py-1 text-[15px]">
            <input
              type="checkbox"
              checked={picked.includes(s.id)}
              onChange={(e) => setPicked(e.target.checked ? [...picked, s.id] : picked.filter((id) => id !== s.id))}
            />
            {s.name} <span className={MUTED}>in {s.org}</span>
          </label>
        ))}
      </fieldset>

      <label className="mt-8 flex items-center gap-3 text-[15px]">
        <input type="checkbox" checked={readOnly} disabled={!offersFull} onChange={(e) => setReadOnly(e.target.checked)} />
        Read only
      </label>
      <p className={`mt-4 text-[13px] ${MUTED}`}>
        What {client} sends and gets back passes through Dray, which can read it and stores none of it.
      </p>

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
