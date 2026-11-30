import type { LinkedOrg, ServerInfo } from "@/types/events";

/// One card on Settings → Servers: an org and the servers linked to it, or
/// `org: null` for the servers linked to none.
export type OrgGroup<T> = { org: LinkedOrg | null; items: T[] };

/// Every org these servers are linked to, once each, in the order the page
/// draws them: `first`'s (This Mac's) leads, the rest by name.
export function orgsOf(orgs: (LinkedOrg | null | undefined)[], first?: string | null): LinkedOrg[] {
  const byId = new Map<string, LinkedOrg>();
  for (const org of orgs) if (org && !byId.has(org.id)) byId.set(org.id, org);
  return [...byId.values()].sort((a, b) => {
    if (a.id === first) return -1;
    if (b.id === first) return 1;
    return a.name.localeCompare(b.name);
  });
}

/// The page's cards: one per org in `orgs`' order, then "No organization".
/// An org no item is in draws no card, so a filter to it is an empty page.
export function groupByOrg<T>(items: T[], orgOf: (item: T) => LinkedOrg | null, orgs: LinkedOrg[]): OrgGroup<T>[] {
  const groups: OrgGroup<T>[] = orgs.map((org) => ({ org, items: [] }));
  const none: OrgGroup<T> = { org: null, items: [] };
  for (const item of items) {
    const org = orgOf(item);
    (groups.find((g) => g.org!.id === org?.id) ?? none).items.push(item);
  }
  return [...groups, none].filter((g) => g.items.length > 0);
}

/// The org filter's value: every org, one org by id, or the unlinked ones.
export type OrgFilter = "all" | "none" | string;

export function shows(filter: OrgFilter, group: OrgGroup<unknown>): boolean {
  if (filter === "all") return true;
  if (filter === "none") return group.org === null;
  return group.org?.id === filter;
}

const MASK = "••••";

/// An address with its host cut to four characters, since the page is
/// screenshotted and shared: `root@203.••••`, `wss://m7q2••••`. The user and
/// scheme stay, as they say how it connects and give nothing away.
export function maskAddress(address: string): string {
  // An SSH line may carry flags (`-p 2222`); the destination is what names it.
  const words = address.trim().replace(/^ssh\s+/, "").split(/\s+/);
  const text = words.find((w) => w.includes("@")) ?? words[words.length - 1];
  const scheme = text.match(/^[a-z]+:\/\//i)?.[0] ?? "";
  const rest = text.slice(scheme.length);
  const at = rest.lastIndexOf("@");
  const user = at >= 0 ? rest.slice(0, at + 1) : "";
  const host = rest.slice(at + 1).split(/[\s/]/)[0];
  return `${scheme}${user}${host.slice(0, 4)}${MASK}`;
}

/// How Dray reaches a server, said in a word: through an SSH login, Dray's
/// relay, or an address the reader pasted.
export function routeOf(server: Pick<ServerInfo, "ssh" | "url" | "kind">): string {
  if (server.kind === "boat") return "Boat sandbox";
  if (server.ssh) return "SSH";
  return /(^|\.)relay\./.test(hostOf(server.url)) ? "Relay" : "Address";
}

/// Whether two addresses name one host, whatever their scheme or path:
/// `https://x.relay…` and `wss://x.relay…/` are the same server.
export function sameHost(a: string, b: string): boolean {
  const host = hostOf(a.replace(/^wss?:/i, "https:"));
  return host !== "" && host === hostOf(b.replace(/^wss?:/i, "https:"));
}

function hostOf(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
}

/// A server's line under its name: how it connects, and where to, masked.
export function connectsVia(server: Pick<ServerInfo, "ssh" | "url" | "kind">): string {
  const route = routeOf(server);
  if (server.kind === "boat") return route;
  const address = server.ssh ?? server.url;
  return address ? `${route} · ${maskAddress(address)}` : route;
}

/// Why a server is not connected, as its row says it: a refused or unanswered
/// connect is "Not reachable", and any address left inside the server's own
/// words is masked like the line beside it.
export function reasonOf(error: string): string {
  if (/^could not reach /i.test(error)) return "Not reachable";
  return error.replace(/\bwss?:\/\/[^\s:/]+(:\d+)?\S*/gi, (url) => maskAddress(url));
}

/// The badge's colour, kept per org across launches by hashing its id rather
/// than by its place in the list, which moves as orgs come and go.
const BADGES = ["bg-blue-500", "bg-orange-500", "bg-emerald-600", "bg-violet-500", "bg-pink-500", "bg-cyan-600"];

export function badgeOf(org: LinkedOrg): string {
  let hash = 0;
  for (const c of org.id) hash = (hash * 31 + c.charCodeAt(0)) | 0;
  return BADGES[Math.abs(hash) % BADGES.length];
}
