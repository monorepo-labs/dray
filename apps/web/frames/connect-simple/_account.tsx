"use client";

import { ChevronDown } from "lucide-react";
import { useState } from "react";

import { AccountForm } from "@/components/account/AccountForm";
import { AppShell } from "@/components/account/AppShell";
import { DeviceList } from "@/components/account/DeviceList";
import { MUTED, ROWS, SECONDARY, TITLE } from "@/components/account/styles";

import { type Access, ClientMark, EMAIL, ServerAccess } from "./_parts";

type Assistant = { name: string; used: string; servers: Access };

const ASSISTANTS: Assistant[] = [
  { name: "Claude", used: "Used this hour", servers: "any" },
  { name: "Claude Code", used: "Used 2h ago", servers: ["Maya's MacBook Pro", "build-box"] },
  { name: "ChatGPT", used: "Read only · Used 3d ago", servers: ["build-box"] },
];

const DEVICES = [
  { id: "1", name: "Maya's MacBook Pro", app: "Desktop", signedIn: "Nov 13, 2026", lastUsed: "This hour", location: "Lisbon, PT" },
  { id: "2", name: "iPhone 16 Pro", app: "iOS", signedIn: "Dec 2, 2026", lastUsed: "2d ago", location: "Lisbon, PT" },
];

const org = { id: "org_k3Lm8a", name: "Okafor Labs", slug: "okafor-labs" };

/// The account page, each assistant with servers of its own.
export function AccountPage({ open }: { open?: string }) {
  return (
    <AppShell org={org} orgs={[org]} user={{ name: "Maya Okafor", email: EMAIL }}>
      <h1 className={TITLE}>Account</h1>
      <AccountForm user={{ name: "Maya Okafor", email: EMAIL, username: "maya" }} />
      <section className="mt-16 flex flex-col gap-4">
        <h2 className="text-[20px] leading-6 tracking-[-0.02em]">Assistants</h2>
        <ul className={ROWS}>
          {ASSISTANTS.map((a) => (
            <Row key={a.name} assistant={a} startOpen={a.name === open} />
          ))}
        </ul>
      </section>
      <DeviceList devices={DEVICES} />
    </AppShell>
  );
}

function Row({ assistant, startOpen }: { assistant: Assistant; startOpen: boolean }) {
  const [open, setOpen] = useState(startOpen);
  const [access, setAccess] = useState(assistant.servers);
  return (
    <li className={open ? "bg-white/[0.04] light:bg-black/[0.03]" : ""}>
      <div className="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex min-w-0 items-center gap-3">
          <ClientMark client={assistant.name} className="size-5" />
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
          <button type="button" className={SECONDARY}>
            Sign out
          </button>
        </div>
      </div>
      {open && (
        <div className="pt-1 pb-3">
          <ServerAccess value={access} onChange={setAccess} inset="px-4 sm:pl-12" />
        </div>
      )}
    </li>
  );
}
