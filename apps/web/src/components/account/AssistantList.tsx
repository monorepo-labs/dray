"use client";

import { ChevronDown } from "lucide-react";
import { useState, useTransition } from "react";

import { setAssistantServers, signOutAssistantHere } from "@/app/app/account/actions";
import type { Servers } from "@/lib/assistants";

import { markOf, type Server, ServerAccess } from "./ConnectParts";
import { BOX, DANGER, ERROR, MUTED, ROWS, SECONDARY } from "./styles";

export type Assistant = { id: string; name: string; used: string; servers: Servers };

/// The assistants signed in to the account, each with servers of its own.
export function AssistantList({ assistants, servers }: { assistants: Assistant[]; servers: Server[] }) {
  return (
    <section className="mt-16 flex flex-col gap-4">
      <h2 className="text-[20px] leading-6 tracking-[-0.02em]">Assistants</h2>
      {assistants.length === 0 ? (
        <div className={`${BOX} px-4 py-8 text-center text-[14px] ${MUTED}`}>No assistants connected</div>
      ) : (
        <ul className={ROWS}>
          {assistants.map((a) => (
            <Row key={a.id} assistant={a} servers={servers} />
          ))}
        </ul>
      )}
    </section>
  );
}

function Row({ assistant, servers }: { assistant: Assistant; servers: Server[] }) {
  const [open, setOpen] = useState(false);
  const [access, setAccess] = useState(assistant.servers);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  const Mark = markOf(assistant.name);

  const pick = (next: Servers) => {
    setAccess(next);
    setError(null);
    start(async () => {
      const refused = await setAssistantServers(assistant.id, next);
      if (!refused) return;
      setAccess(assistant.servers);
      setError(refused);
    });
  };

  return (
    <li className={open ? "bg-white/[0.04] light:bg-black/[0.03]" : ""}>
      <div className="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex min-w-0 items-center gap-3">
          <span className="size-5 shrink-0">{Mark && <Mark className="size-5" />}</span>
          <div className="min-w-0">
            <p className="truncate text-[15px]">{assistant.name}</p>
            <p className={`truncate text-[13px] ${MUTED}`}>{assistant.used}</p>
          </div>
        </div>
        <div className="flex shrink-0 gap-2">
          <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className={`${SECONDARY} gap-2`}>
            Servers
            <span className={MUTED}>{access === "any" ? "Any" : access.length}</span>
            <ChevronDown className={`size-3 transition-transform ${open ? "rotate-180" : ""}`} />
          </button>
          <button
            type="button"
            disabled={pending}
            onClick={() =>
              confirming ? start(async () => setError(await signOutAssistantHere(assistant.id))) : setConfirming(true)
            }
            onBlur={() => setConfirming(false)}
            className={confirming ? DANGER : SECONDARY}
          >
            {confirming ? "Really?" : "Sign out"}
          </button>
        </div>
      </div>
      {error && <p className={`px-4 pb-3 ${ERROR}`}>{error}</p>}
      {open && (
        <div className="pt-1 pb-3">
          <ServerAccess servers={servers} value={access} onChange={pick} inset="px-4 sm:pl-12" />
        </div>
      )}
    </li>
  );
}
