import { openUrl } from "@tauri-apps/plugin-opener";
import { IN_APP } from "@/lib/platform";

/// Opens a web page in the system browser from the app, whose webview opens no
/// new windows, and in a new tab where a browser loads Dray from `dray-serve`.
export function openPage(url: string): void {
  if (IN_APP) void openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}
