import { DownloadIcon } from "@/components/DrayIcons";
import { installCount } from "@/lib/pluginMarket";

/// How often a plugin was installed, beside a download mark. Draws nothing for none.
export default function InstallCount({ count }: { count: number | null | undefined }) {
  const shown = installCount(count);
  if (!shown) return null;
  return (
    <span className="flex items-center gap-1 [&>svg]:size-3.5" aria-label={`${count} ${count === 1 ? "install" : "installs"}`}>
      <DownloadIcon />
      {shown}
    </span>
  );
}
