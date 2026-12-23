"use client";

import { Check, ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import type { Servers } from "@/lib/assistants";
import { authClient } from "@/lib/auth-client";

import { CloseIcon, FIELD, ServerIcon } from "./SignInParts";

export type Server = { id: string; name: string; org: string };

export const CARD = "bg-[#1C1C1C] light:bg-[#F4F4F5]";
export const SMALL = "text-[13px] leading-[18px] text-white/50 light:text-black/50";
const LINK =
  "cursor-pointer text-white/80 underline decoration-white/30 underline-offset-4 transition-colors hover:decoration-white light:text-black/80 light:decoration-black/30 light:hover:decoration-black";
const BUTTON =
  "flex h-14 cursor-pointer items-center justify-center text-[15px] leading-5 outline-none focus-visible:ring-1 focus-visible:ring-current focus-visible:ring-inset disabled:cursor-default disabled:opacity-40";
export const BLUE = `${BUTTON} bg-[#1612F8] font-medium text-white transition-opacity hover:opacity-90`;
export const GRAY = `${BUTTON} ${CARD} text-white/80 transition-colors hover:bg-[#242424] light:text-black/80 light:hover:bg-[#EBEBED]`;

const MARKS = [
  [/^claude/i, ClaudeGlyph],
  [/^(chatgpt|codex|openai)/i, OpenAIGlyph],
  [/^grok/i, GrokGlyph],
] as const;

/// An assistant's own mark, or null for one we have none for: another
/// company's would say it is somebody it isn't.
export function markOf(client: string) {
  return MARKS.find(([is]) => is.test(client.trim()))?.[1] ?? null;
}

/// Every page here is this one narrow column: a mark, a line, and what to do.
export function Column({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[440px]">
      {icon && <div className="mb-6">{icon}</div>}
      <h1 className="text-[28px] leading-8 font-light tracking-[-0.03em] text-balance break-words sm:text-[32px] sm:leading-9">
        {title}
      </h1>
      {children}
    </div>
  );
}

export function Tick({ on, small = false }: { on: boolean; small?: boolean }) {
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center border peer-focus-visible:ring-1 peer-focus-visible:ring-current ${small ? "size-3.5" : "size-[18px]"} ${on ? "border-[#1612F8] bg-[#1612F8] text-white" : "border-white/30 light:border-black/25"}`}
    >
      {on && <Check className={small ? "size-2.5" : "size-3"} strokeWidth={3} />}
    </span>
  );
}

/// Which servers a connection may use. The list is there only while it is one
/// to tick, by name alone: whether a server is up has nothing to do with it.
/// `startsEmpty` is for a page that waits for a button: where a change saves
/// at once, an empty start would cut the assistant off.
export function ServerAccess({
  servers,
  value,
  onChange,
  startsEmpty = false,
  inset = "px-6",
}: {
  servers: Server[];
  value: Servers;
  onChange: (value: Servers) => void;
  startsEmpty?: boolean;
  inset?: string;
}) {
  // Two servers with one name are told apart by org.
  const label = (s: Server) =>
    servers.some((o) => o.id !== s.id && o.name === s.name) ? `${s.name} · ${s.org}` : s.name;
  return (
    <>
      <div className={`relative ${inset}`}>
        <select
          aria-label="Servers it can use"
          value={value === "any" ? "any" : "only"}
          onChange={(e) => onChange(e.target.value === "any" ? "any" : startsEmpty ? [] : servers.map((s) => s.id))}
          className="h-11 w-full cursor-pointer appearance-none rounded-none border border-white/20 bg-transparent pr-10 pl-3 text-[15px] outline-none focus-visible:border-white/60 light:border-black/15 light:focus-visible:border-black/50 [&>option]:bg-white [&>option]:text-black"
        >
          <option value="any">Any of my servers</option>
          <option value="only">Only selected servers</option>
        </select>
        <span aria-hidden className={`pointer-events-none absolute inset-0 flex items-center justify-end ${inset}`}>
          <ChevronDown className="mr-3 size-4 opacity-60" />
        </span>
      </div>
      {value !== "any" && (
        <>
          <ul className="mt-2 max-h-[242px] overflow-y-auto [scrollbar-color:#80808080_transparent] [scrollbar-width:thin]">
            {servers.map((s) => {
              const on = value.includes(s.id);
              return (
                <li key={s.id}>
                  <label
                    className={`flex h-11 cursor-pointer items-center gap-3 text-[15px] transition-colors hover:bg-white/5 light:hover:bg-black/[0.03] ${inset}`}
                  >
                    <span className={`min-w-0 flex-1 truncate ${on ? "" : "opacity-50"}`}>{label(s)}</span>
                    <input
                      type="checkbox"
                      checked={on}
                      onChange={() => onChange(on ? value.filter((id) => id !== s.id) : [...value, s.id])}
                      className="peer sr-only"
                    />
                    <Tick on={on} />
                  </label>
                </li>
              );
            })}
          </ul>
          <p className={`pt-3 pb-2 text-[13px] leading-[18px] ${inset}`}>
            <ServerDocs>Don&apos;t see a server?</ServerDocs>
          </p>
        </>
      )}
    </>
  );
}

/// To the docs on which servers show and how to get one to.
export function ServerDocs({ children }: { children: ReactNode }) {
  return (
    <a href="/docs/reference/missing-server" target="_blank" rel="noreferrer" className={LINK}>
      {children}
    </a>
  );
}

/// The code an agent shows, typed by someone who came without its link.
export function EnterCode({ expired = false }: { expired?: boolean }) {
  return (
    <Column title="Enter the code your assistant shows">
      <form className="mt-8" action="/connect/code">
        <div className="flex flex-col gap-[2px]">
          <div
            className={`px-6 focus-within:shadow-[inset_0_-2px_0_#FFFFFFE6] light:focus-within:shadow-[inset_0_-2px_0_#000000E6] ${CARD}`}
          >
            <input
              name="user_code"
              required
              autoComplete="off"
              spellCheck={false}
              aria-label="Code"
              aria-invalid={expired}
              placeholder="ABCD-EFGH"
              maxLength={12}
              className={`${FIELD} h-20 text-center indent-[0.06em] text-[28px]! tracking-[0.06em] uppercase`}
            />
          </div>
          <button type="submit" className={BLUE}>
            Continue
          </button>
        </div>
        {expired && (
          <p role="alert" className="mt-5 text-[13px] leading-[18px] text-[#FF6467] light:text-[#E5484D]">
            That code has expired. Ask your assistant for a new one.
          </p>
        )}
      </form>
    </Column>
  );
}

/// How it went, and the one thing to do. `account` says who is signed in, where
/// being the wrong person is a likely reason to have landed here.
export function Said({
  ok = false,
  icon = <CloseIcon />,
  account,
  title,
  children,
}: {
  ok?: boolean;
  icon?: ReactNode;
  account?: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <Column
      icon={
        <span
          className={`flex size-9 items-center justify-center ${ok ? "bg-[#1612F8] text-white" : `${CARD} text-white/60 light:text-black/60 [&>svg]:size-4`}`}
        >
          {ok ? <Check className="size-5" /> : icon}
        </span>
      }
      title={title}
    >
      <p className="mt-3 text-[15px] leading-6 text-white/50 light:text-black/50">{children}</p>
      {account && (
        <p className={`mt-8 flex flex-wrap gap-x-3 gap-y-1 ${SMALL}`}>
          {account}
          <button
            type="button"
            className={LINK}
            onClick={async () => {
              await authClient.signOut();
              window.location.reload();
            }}
          >
            Switch account
          </button>
        </p>
      )}
    </Column>
  );
}

/// Said before a code is opened: opening ties it to this account, and the
/// reader may be about to switch to the one that has the servers.
export function NoServers({ email }: { email: string }) {
  return (
    <Said account={email} icon={<ServerIcon />} title="You have no servers yet">
      <ServerDocs>How to add a server</ServerDocs>
    </Said>
  );
}

/// What a sign-in that is over, or was never real, says.
export function ConnectExpired() {
  return <Said title="This sign-in has expired">Start again from your assistant.</Said>;
}
