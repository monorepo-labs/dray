import { channel } from "@/lib/channel";
import { IS_LINUX } from "@/lib/platform";
import { listen } from "@/lib/transport";

/// Whether other windows cover this one whole. A Mac's webview reads as hidden
/// then, and Linux's has to be told (`report_covered`).
let covered = false;
const moved = channel<void>();
if (IS_LINUX)
  void listen<boolean>("window_covered", (e) => {
    covered = e.payload;
    moved.emit();
  }).catch(() => {});

export const isCovered = () => covered;
export const onCoverMoved = moved.subscribe;
