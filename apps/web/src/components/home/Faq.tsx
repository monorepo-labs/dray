"use client";

import Link from "next/link";
import { ArrowRight } from "lucide-react";
import { type FaqEntry, faqSchema } from "@/lib/faq";
import { posthog } from "@/lib/posthog";
import { CARD, CARD_TEXT, Section, TITLE_TYPE } from "@/components/home/Section";

/// Nine questions as native disclosures, all closed to start, then a row out to
/// the full FAQ page; the glide is CSS alone.
export function Faq() {
  return (
    <Section id="faq" className="py-20">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: faqSchema(FAQ) }} />
      <div className="flex flex-col gap-10 lg:flex-row lg:gap-24">
        <div className="flex shrink-0 flex-col gap-3 lg:w-72">
          <h2 className={`text-white light:text-[#0A0A0A] ${TITLE_TYPE}`}>
            FAQs
          </h2>
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-[2px]">
          {FAQ.map((entry) => (
            <Item key={entry.q} entry={entry} />
          ))}
          {/* Quieter than the questions: the way out of the list, not one of them. */}
          <Link
            href="/faq"
            onClick={() => posthog.capture("faq_more_click", {}, { transport: "sendBeacon" })}
            className={`flex items-center justify-between gap-6 bg-[#FFFFFF0D] px-6 py-5 transition-colors hover:bg-[#FFFFFF1A] light:bg-[#FAFAFA] light:hover:bg-[#F4F4F5] ${CARD_TEXT}`}
          >
            Got more questions?
            <ArrowRight aria-hidden strokeWidth={1.8} className="size-4 shrink-0 text-[#8A8A8A]" />
          </Link>
        </div>
      </div>
    </Section>
  );
}

const FAQ: FaqEntry[] = [
  {
    q: "What is Dray?",
    a: "Dray is a free, open-source agentic development environment (ADE) for every coding agent, on Mac, Windows, Linux, iPhone and Android. Run your agents on your computer or on your other machines.",
  },
  {
    q: "Is Dray free?",
    a: "Yes. Dray is free and open source under Apache 2.0.",
  },
  {
    q: "Which agents does Dray support?",
    a: "Dray supports Claude Code, Codex, pi, omp, fx, Grok Build, OpenCode and Antigravity, plus any ACP agent, your own included, added in Settings.",
  },
  {
    q: "Which sandboxes does Dray support?",
    a: "Boat, E2B, Instabox and Agent37 are built in. You can install more from the plugin marketplace, or ask Dray to build a sandbox plugin for any other.",
  },
  {
    q: "Which issue trackers work with Dray?",
    a: "GitHub, GitLab and Linear are built in. Jira and Trello install from the plugin marketplace. For any other tracker, ask Dray to build a plugin for it.",
    link: { label: "Connect a tracker", href: "/docs/settings/issues#connect-a-tracker" },
  },
  {
    q: "Does Dray have MCP?",
    a: "Yes, Dray has an MCP server. Run Dray from inside ChatGPT, Claude, Grok Bot or any other agent: start tasks, check on them and answer their questions, all from that chat. Add https://mcp.drayhq.com/mcp to get started.",
    link: { label: "Set up MCP", href: "/docs/reference/assistants" },
  },
  {
    q: "Is Dray safe to use with my Claude subscription?",
    a: "Yes. Dray runs Anthropic's own Claude Code CLI so it works within their terms.",
  },
  {
    q: "Does Dray send my code off my machine?",
    a: "No. Dray keeps your data on your machine. Your agents talk to their own providers, as usual.",
  },
  {
    q: "Does Dray run on Linux?",
    a: "Yes. The Linux app is in beta: a .deb for Debian and Ubuntu, or an AppImage for other distros with glibc 2.35 or newer, on x64 and arm64. Dray also runs as a server on a Linux box, driven from the app on another machine.",
  },
];

// Height animates through `::details-content` with `interpolate-size`; a
// browser lacking either just toggles, and reduced motion drops the transition.
function Item({ entry: { q, a, link } }: { entry: FaqEntry }) {
  return (
    // A shared `name` makes the group exclusive: opening one closes the rest.
    <details
      name="faq"
      className={`group px-6 py-5 not-open:hover:bg-[#FFFFFF24] light:not-open:hover:bg-[#E7E7E9] light:open:bg-[#1612F8] [interpolate-size:allow-keywords] open:bg-[#1612F8] details-content:h-0 details-content:overflow-clip open:details-content:h-auto motion-safe:transition-colors motion-safe:details-content:transition-[height,content-visibility] motion-safe:details-content:transition-discrete motion-safe:details-content:duration-300 motion-safe:details-content:ease-out ${CARD}`}
    >
      {/* Counted on the click, not on toggle: opening one closes another, and
          that close is no reader's choice. */}
      <summary
        onClick={(e) =>
          posthog.capture("faq_toggle", { question: q, open: !e.currentTarget.parentElement?.hasAttribute("open") })
        }
        className="flex cursor-pointer list-none items-center justify-between gap-6 [&::-webkit-details-marker]:hidden">
        <span className={`${CARD_TEXT} light:group-open:text-white`}>{q}</span>
        {/* A plus whose upright bar turns flat when open, leaving Paper's minus. */}
        <span aria-hidden className="relative size-[11px] shrink-0 text-[#8A8A8A] group-open:text-white">
          <span className="absolute inset-x-0 top-1/2 h-[1.5px] -translate-y-1/2 bg-current" />
          <span className="absolute inset-x-0 top-1/2 h-[1.5px] -translate-y-1/2 rotate-90 bg-current group-open:rotate-0 motion-safe:transition-transform motion-safe:duration-300" />
        </span>
      </summary>
      <p className="pt-2.5 text-[15px] leading-[22px] text-[#FFFFFFCC]">{a}</p>
      {link && (
        <a
          href={link.href}
          className="mt-3 inline-block text-[15px] leading-[22px] text-white underline decoration-white/40 underline-offset-4 transition-colors hover:decoration-white"
        >
          {link.label}
        </a>
      )}
    </details>
  );
}
