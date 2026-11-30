import { open } from "@tauri-apps/plugin-dialog";

import { IS_LINUX } from "@/lib/platform";
import { invoke } from "@/lib/transport";

/// Asks the reader for files, or a folder with `directory`, and resolves to
/// the paths chosen: empty on cancel. Linux takes Dray's own GTK chooser
/// (`pick_paths`), since the plugin there needs a portal or `zenity` and,
/// with neither, resolves as if cancelled without ever showing a window.
export async function pickPaths(opts: { directory?: boolean; multiple?: boolean; title?: string }): Promise<string[]> {
  const { directory = false, multiple = false, title } = opts;
  if (IS_LINUX) return invoke<string[]>("pick_paths", { directory, multiple, title: title ?? null });
  const picked = await open({ directory, multiple, title });
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}
