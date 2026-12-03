import { useId } from "react";

import { CONTACT } from "@/lib/plans";

import { CheckList } from "./CheckList";
import { CARD_TITLE, SECONDARY, SURFACE, TITLE } from "./ui";

/// The last card after the plans: more than Max, by writing to us. On the
/// pricing page it carries a button; on the plan pick the whole card is the link.
export function ContactCard({ button = false }: { button?: boolean }) {
  const body = (
    <>
      <div className="flex flex-col gap-6">
        <MailMark />
        <div className="flex flex-col gap-2">
          <h3 className={CARD_TITLE}>{CONTACT.name}</h3>
          <p className={TITLE}>{CONTACT.title}</p>
        </div>
      </div>
      {button && (
        <a href={CONTACT.href} className={`${SECONDARY} w-full`}>
          {CONTACT.title}
        </a>
      )}
      <CheckList items={CONTACT.items} />
    </>
  );
  return button ? (
    <div className={`flex flex-col gap-8 p-6 ${SURFACE}`}>{body}</div>
  ) : (
    <a href={CONTACT.href} className={`flex flex-col gap-8 p-6 transition-colors hover:bg-site-raised ${SURFACE}`}>
      {body}
    </a>
  );
}

/// An envelope, filled like the plan marks, its flap cut out.
function MailMark() {
  const cut = `mail-cut-${useId()}`;
  return (
    <svg aria-hidden width={24} height={24} viewBox="0 0 24 24" className="shrink-0">
      <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
        <rect width="24" height="24" fill="white" />
        <path d="m4 8 8 5.5L20 8" fill="none" stroke="black" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      </mask>
      <rect x="3" y="5" width="18" height="14" rx="2" mask={`url(#${cut})`} fill="currentColor" stroke="currentColor" strokeWidth="2" />
    </svg>
  );
}
