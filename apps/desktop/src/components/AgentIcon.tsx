import { useSyncExternalStore } from "react";

import { acpInfo, acpLabel, type AcpHarness, isAcpHarness, onAcpAgentsChanged } from "@/lib/acpAgents";
import { cn } from "@/lib/utils";
import type { Harness } from "@/types/events";

/// The agents' own marks, drawn wherever a session's harness is named.
///
/// `currentColor` for [`LinearIcon`](./LinearIcon.tsx)'s reason: these sit in a
/// row of muted chrome, and a saturated logo would be the loudest thing on a
/// surface whose job is to be quiet. It also lets one selected icon go
/// `text-foreground` while the others stay muted, which is the whole of how the
/// picker shows which agent is on.
function ClaudeIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="Claude"
    >
      <path d="M4.709 15.955l4.72-2.647.079-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.081-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z" />
    </svg>
  );
}

function OpenAiIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="OpenAI"
    >
      <path d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.4590a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997z" />
    </svg>
  );
}

/// fx's own wordmark, the `fx` glyph from fx.sh's nav, redrawn on
/// `currentColor`. The triangle it replaces was Vercel's — right while fx rode
/// the gateway, wrong as fx's own mark now that the agent is the subject.
///
/// Its native viewBox is kept (`166.241 0 155.861 156`): the coordinates are
/// the glyph's own, and rescaling to 24 to match the others buys nothing but
/// rounding. `fill-rule="evenodd"` is load-bearing — the counter inside the
/// glyph is a hole cut by a second contour in the one path, which the default
/// `nonzero` fills in as a slightly wrong solid blob. Monochrome by design, so
/// `brand` leaves it on `currentColor`.
function FxIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="166.241 0 155.861 156"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="fx"
    >
      <path
        fillRule="evenodd"
        clipRule="evenodd"
        d="M237.89 0C243.18 0 249.38 1.42 253.03 3.07L255.09 4.01L250.08 18.63L247.68 17.75C244.9 16.72 241.94 15.8 238.49 15.8C234.98 15.8 232.79 16.56 231.08 18.32C229.23 20.23 227.63 23.64 226.23 29.76L226.23 29.76L226.23 29.76L225.14 34.85H241.67L260.43 34.95L260.69 34.95L260.84 35.17L278.85 61.63L296.74 34.95H320.87L291.68 76.74L322.1 119.75H299.33L299.18 119.55L241.14 40.48L239.35 49.4H222.07L205.69 127.21C203.93 135.71 201.19 142.84 196.78 147.87C192.27 153.01 186.2 155.75 178.34 155.75C174.18 155.75 170.75 155.11 167.91 154.11L166.24 153.52V137.18L166.9 137.4L169.53 138.28C172.18 139.16 174.41 139.8 177.14 139.8C178.53 139.8 179.7 139.53 180.73 138.98C181.76 138.43 182.68 137.6 183.52 136.44C185.3 133.99 186.72 130.13 187.9 124.67L203.76 49.4H189.87L191.76 39.44L192.04 39.35L206.82 34.47L208.15 28.64C210.52 18.21 213.77 10.94 218.71 6.32C223.74 1.61 230.13 0 237.89 0ZM273.99 99.08L260.07 120.25H234.54L261 82.02L273.99 99.08Z"
      />
    </svg>
  );
}

/// pi's own mark, from its press kit, redrawn on `currentColor`. MIT,
/// © Earendil Inc. & Contributors, credited in the root README beside the
/// ported themes.
///
/// The primary logo rather than the badge: the badge carries its own `#09090b`
/// rounded plate, which is a second surface inside a row of chrome that already
/// has one. Two paths of flat geometry, kept at their native 800 viewBox — the
/// coordinates are exact multiples of the grid the mark is drawn on, and
/// rescaling to 24 to match the others buys nothing but rounding.
///
/// `fill-rule="evenodd"` is load-bearing: the P's counter is a hole cut by a
/// second contour in the same path, and the default `nonzero` fills it in —
/// which reads as a slightly wrong solid blob rather than as a bug.
function PiIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 800 800"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="pi"
    >
      <path
        fillRule="evenodd"
        d="M165.29 165.29H517.36V400H400V517.36H282.65V634.72H165.29ZM282.65 282.65V400H400V282.65Z"
      />
      <path d="M517.36 400H634.72V634.72H517.36Z" />
    </svg>
  );
}

/// omp's own mark from its repo (`assets/icon.svg`, MIT), redrawn on
/// `currentColor`: pi's symbol with a plug on its right leg. The plug keeps
/// its orange under `brand`, as Claude's rust does. The plug's prongs are holes
/// (`evenodd`), and the decorative dots are left out, lost at 16px anyway.
function OmpIcon({ className, brand }: { className?: string; brand?: boolean }) {
  return (
    <svg
      viewBox="0 -15 120 120"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="omp"
    >
      <rect x="10" y="8" width="100" height="12" rx="2" />
      <rect x="25" y="20" width="12" height="62" rx="2" />
      <rect x="75" y="20" width="12" height="40" rx="2" />
      <path
        fillRule="evenodd"
        className={cn(brand && "text-[#f97316]")}
        fill="currentColor"
        d="M74 55H88A3 3 0 0 1 91 58V68A3 3 0 0 1 88 71H74A3 3 0 0 1 71 68V58A3 3 0 0 1 74 55ZM76 59V67H79V59ZM82 59V67H85V59Z"
      />
    </svg>
  );
}

/// Claude's own rust. The one saturated colour allowed on these marks, and it
/// is a brand constant rather than a theme token — no palette should be able to
/// move it, and no other surface should be able to reach for it. OpenAI's mark
/// has no counterpart: it is monochrome by design, so `brand` leaves it on
/// `currentColor` and the row still reads as one set.
const CLAUDE_RUST = "text-[#d97757]";

/// The mark for a harness, so a caller with a `Harness` in hand never has to
/// branch on it. One place to add the next agent's.
///
/// `brand` where the mark is the subject — the agent picker, and the trigger
/// that names which agent is running. Everywhere else it stays `currentColor`,
/// so a mark used as a bullet in a row of muted chrome does not become the
/// loudest thing on it.
export default function AgentIcon({
  harness,
  className,
  brand = false,
}: {
  harness: Harness;
  className?: string;
  brand?: boolean;
}) {
  if (isAcpHarness(harness)) return <AcpAgentIcon harness={harness} className={className} />;
  switch (harness) {
    case "codex":
      return <OpenAiIcon className={className} />;
    // Monochrome by design, like OpenAI's, so `brand` leaves it on
    // `currentColor` and the row still reads as one set.
    case "pi":
      return <PiIcon className={className} />;
    case "omp":
      return <OmpIcon className={className} brand={brand} />;
    case "fx":
      return <FxIcon className={className} />;
    case "grok":
      // The same mark fx's `grok` provider draws, and deliberately one
      // component rather than two: it names xAI's model either way, and a
      // second copy is a second thing to redraw when the logo moves.
      return <GrokIcon className={className} />;
    case "opencode":
      return <OpenCodeIcon className={className} />;
    case "antigravity":
      return <AntigravityIcon className={className} brand={brand} />;
    default:
      return <ClaudeIcon className={cn(brand && CLAUDE_RUST, className)} />;
  }
}

/// An added agent: the registry's own icon where it has one, else its first
/// letter on a tile, so two added agents still read apart.
function AcpAgentIcon({ harness, className }: { harness: AcpHarness; className?: string }) {
  const info = useSyncExternalStore(onAcpAgentsChanged, () => acpInfo(harness));
  const label = acpLabel(harness);
  if (info?.icon) {
    // Registry icons are one-colour SVGs on `currentColor`, which an `<img>`
    // paints black. As a mask they take the text colour like the other marks.
    const mask = `url("${info.icon}") center / contain no-repeat`;
    return (
      <span
        role="img"
        aria-label={label}
        className={cn("block size-4 shrink-0 bg-current", className)}
        style={{ mask, WebkitMask: mask }}
      />
    );
  }
  return (
    <span
      role="img"
      aria-label={label}
      className={cn(
        "flex size-4 shrink-0 items-center justify-center rounded-[4px] bg-current/15 text-[9px] font-semibold leading-none uppercase",
        className,
      )}
    >
      {label.slice(0, 1)}
    </span>
  );
}

/// OpenCode's block letter: a tall frame with the lower half of its counter
/// filled in a lighter shade. Monochrome, so it stays on `currentColor`.
function OpenCodeIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="OpenCode"
    >
      <path fillRule="evenodd" d="M4 1h16v22H4Zm4 4v14h8V5Z" />
      <path d="M8 12h8v7H8Z" opacity="0.45" />
    </svg>
  );
}

/// Antigravity's arch, the one path of its favicon. Google paints it in its
/// four colours, so `brand` lays them on as one gradient; elsewhere it is
/// `currentColor` like the rest.
function AntigravityIcon({ className, brand }: { className?: string; brand: boolean }) {
  const fill = brand ? "url(#agy-brand)" : "currentColor";
  return (
    <svg viewBox="11.8 13 88 88" className={cn("size-4 shrink-0", className)} role="img" aria-label="Antigravity">
      {brand && (
        <defs>
          <linearGradient id="agy-brand" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#00B95C" />
            <stop offset="0.35" stopColor="#FBBC04" />
            <stop offset="0.6" stopColor="#FC413D" />
            <stop offset="0.85" stopColor="#3186FF" />
          </linearGradient>
        </defs>
      )}
      <path
        fill={fill}
        d="M89.6992 93.695C94.3659 97.195 101.366 94.8617 94.9492 88.445C75.6992 69.7783 79.7825 18.445 55.8659 18.445C31.9492 18.445 36.0325 69.7783 16.7825 88.445C9.78251 95.445 17.3658 97.195 22.0325 93.695C40.1159 81.445 38.9492 59.8617 55.8659 59.8617C72.7825 59.8617 71.6159 81.445 89.6992 93.695Z"
      />
    </svg>
  );
}

/// Vercel's triangle, for fx's gateway provider.
function VercelIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      role="img"
      aria-label="Vercel"
    >
      <path d="m12 1.608 12 20.784H0Z" />
    </svg>
  );
}

/// Grok's own swoosh, not xAI's X: the provider is the Grok subscription, and
/// an X beside two marks that name their product reads as the social network.
/// `fill-rule="evenodd"` for `FxIcon`'s reason — the tail is cut out of the
/// body by a second contour in the one path.
function GrokIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("size-4 shrink-0", className)}
      fill="currentColor"
      fillRule="evenodd"
      role="img"
      aria-label="Grok"
    >
      <path d="M9.27 15.29l7.978-5.897c.391-.29.95-.177 1.137.272.98 2.369.542 5.215-1.41 7.169-1.951 1.954-4.667 2.382-7.149 1.406l-2.711 1.257c3.889 2.661 8.611 2.003 11.562-.953 2.341-2.344 3.066-5.539 2.388-8.42l.006.007c-.983-4.232.242-5.924 2.75-9.383.06-.082.12-.164.179-.248l-3.301 3.305v-.01L9.267 15.292M7.623 16.723c-2.792-2.67-2.31-6.801.071-9.184 1.761-1.763 4.647-2.483 7.166-1.425l2.705-1.25a7.808 7.808 0 00-1.829-1A8.975 8.975 0 005.984 5.83c-2.533 2.536-3.33 6.436-1.962 9.764 1.022 2.487-.653 4.246-2.34 6.022-.599.63-1.199 1.259-1.682 1.925l7.62-6.815" />
    </svg>
  );
}

/// The mark for one of fx's providers, keyed by the id in `FX_PROVIDERS`.
/// Codex's is OpenAI's — one vendor, one mark, whichever side of the menu
/// names it.
export function ProviderIcon({
  provider,
  className,
}: {
  provider: string;
  className?: string;
}) {
  switch (provider) {
    case "codex":
      return <OpenAiIcon className={className} />;
    case "grok":
      return <GrokIcon className={className} />;
    default:
      return <VercelIcon className={className} />;
  }
}
