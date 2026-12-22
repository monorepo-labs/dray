import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";

const KEY = "dray.autoMergeHintHidden";

/// Whether the Auto merge strip under a merge card is gone for good on this
/// device: the reader turned Auto merge on once, or picked Don't show again.
/// Settings → Agents is where it changes after that.
export const autoMergeHintHidden = (): boolean => readLocalStorage(KEY, false);

export const hideAutoMergeHint = (): void => writeLocalStorage(KEY, true);
