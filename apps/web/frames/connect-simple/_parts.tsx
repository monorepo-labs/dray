"use client";

import { Check, ChevronDown } from "lucide-react";
import { useState, type ReactNode } from "react";

import { CloseIcon, FIELD } from "@/components/account/SignInParts";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";

const CLIENT = "Claude Code";
const CODE = "3ZCE-V8JB";
export const EMAIL = "maya@okafor.dev";
const SERVERS = ["Maya's MacBook Pro", "build-box", "Home Mac mini"];

/// Servers a connection may use: any, those linked later included, or only
/// the names picked.
export type Access = "any" | string[];

const CARD = "bg-[#1C1C1C] light:bg-[#F4F4F5]";
const SMALL = "text-[13px] leading-[18px] text-white/50 light:text-black/50";
const LINK = "cursor-pointer text-white/80 underline decoration-white/30 underline-offset-4 transition-colors hover:decoration-white light:text-black/80 light:decoration-black/30 light:hover:decoration-black";
const BUTTON = "flex h-14 cursor-pointer items-center justify-center text-[15px] leading-5 outline-none focus-visible:ring-1 focus-visible:ring-current focus-visible:ring-inset disabled:cursor-default disabled:opacity-40";
const BLUE = `${BUTTON} bg-[#1612F8] font-medium text-white transition-opacity hover:opacity-90`;
const GRAY = `${BUTTON} ${CARD} text-white/80 transition-colors hover:bg-[#242424] light:text-black/80 light:hover:bg-[#EBEBED]`;

export function ClientMark({ client, className }: { client: string; className: string }) {
  const Glyph = client.startsWith("Claude") ? ClaudeGlyph : OpenAIGlyph;
  return <Glyph className={`shrink-0 ${className}`} />;
}

/// Every page here is this one narrow column: a mark, a line, and what to do.
function Column({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[440px]">
      {icon && <div className="mb-6">{icon}</div>}
      <h1 className="text-[28px] leading-8 font-light tracking-[-0.03em] text-balance sm:text-[32px] sm:leading-9">{title}</h1>
      {children}
    </div>
  );
}

function Tick({ on, small = false }: { on: boolean; small?: boolean }) {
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
export function ServerAccess({ servers = SERVERS, value, onChange, inset = "px-6" }: { servers?: string[]; value: Access; onChange: (value: Access) => void; inset?: string }) {
  return (
    <>
      <div className={`relative ${inset}`}>
        <select
          aria-label="Servers it can use"
          value={value === "any" ? "any" : "only"}
          onChange={(e) => onChange(e.target.value === "any" ? "any" : servers)}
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
            {servers.map((name) => {
              const on = value.includes(name);
              return (
                <li key={name}>
                  <label className={`flex h-11 cursor-pointer items-center gap-3 text-[15px] transition-colors hover:bg-white/5 light:hover:bg-black/[0.03] ${inset}`}>
                    <span className={`min-w-0 flex-1 truncate ${on ? "" : "opacity-50"}`}>{name}</span>
                    <input type="checkbox" checked={on} onChange={() => onChange(on ? value.filter((n) => n !== name) : [...value, name])} className="peer sr-only" />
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

/// To the docs on what puts a server in the list.
export function ServerDocs({ children }: { children: ReactNode }) {
  return (
    <a href="https://www.drayhq.com/docs/cli/servers#link-to-an-org" target="_blank" rel="noreferrer" className={LINK}>
      {children}
    </a>
  );
}

/// Who is asking, what to check, which servers. With no code to compare, the
/// address it sends the reader back to is what tells a stranger's request apart.
export function Allow({ client = CLIENT, back, servers = SERVERS, only = false }: { client?: string; back?: string; servers?: string[]; only?: boolean }) {
  const [access, setAccess] = useState<Access>(only ? servers : "any");
  const [readOnly, setReadOnly] = useState(false);
  return (
    <Column icon={<ClientMark client={client} className="size-9" />} title={`Connect ${client}?`}>
      <form className="mt-8">
        <div className="flex flex-col gap-[2px]">
          <div className={`flex flex-col gap-2 px-6 py-5 ${CARD}`}>
            <p className={SMALL}>{back ? "Sends you back to" : `Check that ${client} shows this code`}</p>
            <p className={back ? "text-[20px] leading-7" : "text-[32px] leading-9 tracking-[0.06em] tabular-nums"}>{back ?? CODE}</p>
          </div>
          <div className={`pt-5 ${access === "any" ? "pb-6" : "pb-4"} ${CARD}`}>
            <p aria-hidden className={`px-6 pb-3 ${SMALL}`}>
              Servers it can use
            </p>
            <ServerAccess servers={servers} value={access} onChange={setAccess} />
          </div>
          <div className="grid grid-cols-2 gap-[2px]">
            <button type="button" className={GRAY}>
              Cancel
            </button>
            <button type="submit" disabled={access.length === 0} className={BLUE}>
              {readOnly ? "Allow read only" : "Allow"}
            </button>
          </div>
        </div>
        <label className={`mt-5 flex w-fit cursor-pointer items-center gap-2 transition-colors hover:text-white light:hover:text-black ${SMALL}`}>
          <input type="checkbox" checked={readOnly} onChange={() => setReadOnly(!readOnly)} className="peer sr-only" />
          <Tick on={readOnly} small />
          Read only
        </label>
      </form>
    </Column>
  );
}

export function EnterCode({ expired = false }: { expired?: boolean }) {
  return (
    <Column title="Enter the code your assistant shows">
      <form className="mt-8">
        <div className="flex flex-col gap-[2px]">
          <div className={`px-6 focus-within:shadow-[inset_0_-2px_0_#FFFFFFE6] light:focus-within:shadow-[inset_0_-2px_0_#000000E6] ${CARD}`}>
            <input
              name="code"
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
export function Said({ ok = false, icon = <CloseIcon />, account = false, title, children }: { ok?: boolean; icon?: ReactNode; account?: boolean; title: string; children: ReactNode }) {
  return (
    <Column
      icon={
        <span className={`flex size-9 items-center justify-center ${ok ? "bg-[#1612F8] text-white" : `${CARD} text-white/60 light:text-black/60 [&>svg]:size-4`}`}>
          {ok ? <Check className="size-5" /> : icon}
        </span>
      }
      title={title}
    >
      <p className="mt-3 text-[15px] leading-6 text-white/50 light:text-black/50">{children}</p>
      {account && (
        <p className={`mt-8 flex flex-wrap gap-x-3 gap-y-1 ${SMALL}`}>
          {EMAIL}
          <button type="button" className={LINK}>
            Switch account
          </button>
        </p>
      )}
    </Column>
  );
}
