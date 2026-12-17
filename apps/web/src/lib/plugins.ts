/// The plugin marketplace's listing, as monorepo-labs/dray-plugins publishes
/// it on every merge. The app and `dray plugin add` read the same file.
export const PLUGINS_INDEX = process.env.DRAY_PLUGINS_INDEX || "https://monorepo-labs.github.io/dray-plugins/index.json";
export const PLUGINS_REGISTRY = "https://github.com/monorepo-labs/dray-plugins";

export type PluginListing = {
  name: string;
  kind: string;
  title: string;
  description: string;
  author: string;
  repo: string;
  commit: string;
  path?: string;
  version?: string;
  icon?: string;
  /// Downloads of its release files, GitHub's count, written in daily.
  installs?: number;
};

const COMPACT = new Intl.NumberFormat("en", { notation: "compact" });

/// "1 install", "12 installs", "1.2K installs"; nothing for none.
export const installsLabel = (n?: number) =>
  typeof n === "number" && Number.isInteger(n) && n > 0 ? `${COMPACT.format(n)} ${n === 1 ? "install" : "installs"}` : null;

const KINDS: Record<string, string> = { sandbox: "Sandbox" };
export const kindLabel = (kind: string) => KINDS[kind] ?? kind;

/// Every listing, read again at most every ten minutes. A failed read is an
/// empty list, so the page still builds and says where to look.
export async function loadPlugins(): Promise<PluginListing[]> {
  try {
    const res = await fetch(PLUGINS_INDEX, { next: { revalidate: 600 } });
    if (!res.ok) return [];
    const index = (await res.json()) as { plugins?: unknown };
    if (!Array.isArray(index.plugins)) return [];
    return index.plugins.filter(
      (p): p is PluginListing =>
        !!p && typeof p === "object" && ["name", "title", "description", "author", "repo", "commit"].every((k) => typeof (p as Record<string, unknown>)[k] === "string"),
    );
  } catch {
    return [];
  }
}

/// Where a listing's code is, at the commit Dray installs.
export function sourceUrl(p: PluginListing): string {
  const at = `https://github.com/${p.repo}/tree/${p.commit}`;
  return p.path ? `${at}/${p.path}` : at;
}
