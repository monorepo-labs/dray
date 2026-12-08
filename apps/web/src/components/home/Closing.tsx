"use client";

import { useRef, useState } from "react";

import { DownloadButton, WindowsButton } from "@/components/DownloadButton";
import { LinuxMenu } from "@/components/LinuxMenu";
import { EmailLink } from "@/components/home/EmailLink";
import { StoreButtons } from "@/components/home/PhoneDownloads";
import { CARD_TITLE, LABEL as LABEL_TYPE, Title, TITLE_TYPE } from "@/components/home/Section";
import { Stripes } from "@/components/home/Stripes";
import { FEEDBACK, INSTALL_LINE, REPO, SPONSOR } from "@/lib/links";
import { VS_PAGES } from "@/lib/vs-pages";

const LABEL_MONO = `${LABEL_TYPE} text-white/70`;

const LINKS = [
  { label: "Docs", href: "/docs" },
  { label: "Changelog", href: "/changelog" },
  { label: "llms.txt", href: "/llms.txt" },
  { label: "GitHub", href: REPO, out: true },
  { label: "X", href: FEEDBACK, out: true },
  { label: "Help", href: "/help" },
  { label: "Privacy", href: "/docs/reference/privacy" },
  { label: "Terms", href: "/docs/reference/terms" },
  { label: "Sponsor", href: SPONSOR },
];

/// The last blue band: the closing line, both ways in, and the footer.
/// `plain` is the comparison pages' take, from their design: labels in the
/// body face rather than mono, no release-stage tags, store buttons alone on a phone.
export function Closing({
  lead = "Your subscription, your favourite harness.",
  rest = "Mix and switch freely.",
  plain = false,
}: { lead?: string; rest?: string; plain?: boolean } = {}) {
  const LABEL = plain ? "text-[13px] leading-[18px] font-medium text-white/70" : LABEL_MONO;
  return (
    <section data-scheme="dark" className={`relative flex flex-col overflow-clip bg-[#1612F8] px-5 sm:px-8 ${plain ? "pt-24 lg:pt-[140px]" : "pt-[120px]"}`}>
      <Stripes />
      <Tiles />

      <div className="relative mx-auto w-full max-w-[960px]">
        {plain ? (
          <h2 className={`text-balance text-white ${TITLE_TYPE} max-sm:text-[26px]`}>
            {lead} <span className="sm:block">{rest}</span>
          </h2>
        ) : (
          <Title lead={lead}>
            <span className="text-white sm:block">{rest}</span>
          </Title>
        )}

        <div className="mt-12 grid gap-[2px] sm:grid-cols-2 lg:mt-20">
          <Way label="On your devices" title="Download the app." labelClass={LABEL}>
            {/* A phone can't install the desktop apps: its own store button
                and the link mailed for later, like the hero's. */}
            <div className="sm:hidden">
              <StoreButtons from="cta" android={plain ? "Get it on Android" : undefined} />
              {!plain && <EmailLink from="cta" onBlue className="mt-3" />}
            </div>
            <div className="flex flex-wrap items-center gap-3 max-sm:hidden">
              <DownloadButton from="cta" className="inline-flex h-10 items-center gap-2 rounded-[6px] bg-white px-4 text-[14px] leading-5 font-medium text-[#0B0B0F] shadow-[inset_0_-1px_0_#4D4C4C,0_1px_2px_#00000040] transition-opacity hover:opacity-90 [&>svg]:-mt-0.5" />
              <LinuxMenu from="cta" tags={!plain} className="inline-flex h-10 cursor-pointer items-center gap-2 rounded-[6px] border border-white/30 px-4 text-[14px] leading-5 font-medium text-white transition-colors hover:bg-white/10" />
              <WindowsButton from="cta" beta={plain ? undefined : "text-white/70"} className="inline-flex h-10 items-center gap-2 rounded-[6px] border border-white/30 px-4 text-[14px] leading-5 font-medium text-white transition-colors hover:bg-white/10" />
            </div>
          </Way>
          <Way label="On a server" title="Install the CLI." line="Run tasks on a remote Linux or macOS machine." labelClass={LABEL}>
            <CopyLine labelClass={LABEL} plain={plain} />
          </Way>
        </div>
      </div>

      <footer className="relative mx-auto mt-[120px] flex w-full max-w-[960px] flex-col gap-6 pb-[220px] lg:mt-[140px]">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <p className={LABEL}>© {new Date().getFullYear()} Dray</p>
          <nav aria-label="Footer" className="flex flex-wrap gap-x-6 gap-y-2">
            {LINKS.map((l) => (
              <a
                key={l.label}
                href={l.href}
                {...(l.out ? { target: "_blank", rel: "noopener noreferrer" } : {})}
                className={`${LABEL} transition-colors hover:text-white`}
              >
                {l.label}
              </a>
            ))}
          </nav>
          <p className={LABEL}>Free and open source</p>
        </div>
        <nav aria-label="Compare" className="flex flex-wrap gap-x-6 gap-y-2">
          <a href="/vs" className={`${LABEL} opacity-70 transition-opacity hover:opacity-100`}>
            Compare
          </a>
          {VS_PAGES.map((c) => (
            <a key={c.slug} href={`/vs/${c.slug}`} className={`${LABEL} transition-colors hover:text-white`}>
              {c.name}
            </a>
          ))}
        </nav>
      </footer>
    </section>
  );
}

/// One of the two ways in: a label, a line, and the thing to do at the foot.
function Way({
  label,
  title,
  line,
  labelClass,
  children,
}: {
  label: string;
  title: string;
  line?: string;
  labelClass: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex min-h-[200px] min-w-0 flex-col justify-between gap-8 bg-white/10 p-6">
      <div className="flex flex-col gap-1.5">
        <p className={labelClass}>{label}</p>
        <h3 className={CARD_TITLE}>{title}</h3>
        {line && <p className="text-[15px] leading-[22px] text-white/70">{line}</p>}
      </div>
      {children}
    </div>
  );
}

/// The install line with a Copy that says when it worked. Scrolls rather than
/// wraps, since a command broken over two lines reads as two commands.
function CopyLine({ labelClass, plain }: { labelClass: string; plain: boolean }) {
  const [copied, setCopied] = useState(false);
  const line = useRef<HTMLSpanElement>(null);

  return (
    <div className="flex h-10 items-center gap-3 rounded-[6px] bg-[#0B0A6E] px-3.5">
      <code className={`min-w-0 flex-1 overflow-x-auto text-[12px] leading-4 whitespace-nowrap text-[#CFCFCF] [scrollbar-width:none] ${plain ? "font-inter" : "font-mono tracking-[-0.02em]"}`}>
        <span className="text-[#FFE14D] select-none">$ </span>
        <span ref={line}>{INSTALL_LINE}</span>
      </code>
      <button
        type="button"
        onClick={() =>
          void navigator.clipboard.writeText(INSTALL_LINE).then(
            () => {
              setCopied(true);
              setTimeout(() => setCopied(false), 1500);
            },
            // Clipboard refused: select the line so ⌘C takes it instead.
            () => line.current && window.getSelection()?.selectAllChildren(line.current),
          )
        }
        className={`${labelClass} shrink-0 transition-colors hover:text-white`}
      >
        <span aria-live="polite">{copied ? "Copied" : "Copy"}</span>
      </button>
    </div>
  );
}

/// The darker tile band along the foot and a few loose lit tiles, anchored to
/// the bottom so the band stays at the foot however tall the stack gets. The
/// drawn 1440 sits in the middle of 3840, so wide screens get more of the band.
function Tiles() {
  return (
    <svg
      aria-hidden
      viewBox="-1200 0 3840 960"
      width="3840"
      height="960"
      shapeRendering="crispEdges"
      className="pointer-events-none absolute bottom-0 left-1/2 -translate-x-1/2"
    >
      <path d="M-1200 900h3840v60h-3840z" fill="#00000033" />
      <path
        d="M0 840h180v60h-180zM1020 840h300v60h-300zM-1080 840h120v60h-120zM-540 840h240v60h-240zM1560 840h180v60h-180zM2100 840h240v60h-240z"
        fill="#0000001A"
      />
      <path
        d="M0 780h180v60h-180zM180 840h120v60h-120zM480 840h240v60h-240zM960 840h60v60h-60zM1020 780h300v60h-300zM1320 840h60v60h-60zM120 600h60v60h-60zM660 540h60v60h-60zM1260 600h60v60h-60zM-900 840h180v60h-180zM-660 780h120v60h-120zM-240 840h180v60h-180zM-300 600h60v60h-60zM-840 480h60v60h-60zM1500 780h120v60h-120zM1680 840h120v60h-120zM1920 840h60v60h-60zM2160 780h120v60h-120zM1620 540h60v60h-60zM2040 600h60v60h-60z"
        fill="#FFFFFF14"
      />
    </svg>
  );
}
