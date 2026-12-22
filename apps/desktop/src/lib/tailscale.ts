import type { TailscaleNeed } from "@/types/events";

/// Tailscale's admin page for HTTPS certificates, where `tailscale serve`
/// named no page of its own.
export const TAILSCALE_DNS_PAGE = "https://login.tailscale.com/admin/dns";
export const TAILSCALE_DOWNLOAD = "https://tailscale.com/download";

const download = (platform: string) => `${TAILSCALE_DOWNLOAD}/${platform}`;

export type GuideStep = { text: string; links?: { label: string; url: string }[] };

/// Tailscale setup, step by step: the server and every device that connects
/// to it must be on one tailnet, so the steps name both. The docs carry the
/// same steps (reference/remote-access.mdx); change them together.
export const GUIDE: GuideStep[] = [
  {
    text: "Install Tailscale on this server",
    links: [
      { label: "Mac", url: download("mac") },
      { label: "Linux", url: download("linux") },
      { label: "Windows", url: download("windows") },
    ],
  },
  {
    text: "Install it on each device you connect from",
    links: [
      { label: "iPhone", url: download("ios") },
      { label: "Android", url: download("android") },
      { label: "Mac", url: download("mac") },
      { label: "Windows", url: download("windows") },
    ],
  },
  { text: "Sign in to the same tailnet on all of them" },
  { text: "Turn on HTTPS certificates for the tailnet", links: [{ label: "DNS settings", url: TAILSCALE_DNS_PAGE }] },
  { text: "Pick Tailscale here, then pair each device from its QR" },
];

/// The row's label for what Tailscale still wants on the server.
export function needLine(need: TailscaleNeed): string {
  switch (need.kind) {
    case "install":
      return "Tailscale isn't installed";
    case "start":
      return "Tailscale isn't running";
    case "sign_in":
      return "Signed out of Tailscale";
    case "https":
      return "HTTPS certificates are off for this tailnet";
    case "operator":
      return "Dray can't run tailscale serve";
    case "taken":
      return `Tailscale already serves ${need.target}`;
  }
}
