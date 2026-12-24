import type { KeyboardEvent } from "react";

import { IS_MAC } from "@/lib/platform";

/// Whether the press is select-all outside any field, whose own it stays.
export function selectsAll(e: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  inField: boolean;
}): boolean {
  const mod = IS_MAC ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  return mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "a" && !e.inField;
}

/// Keeps a dialog's select-all inside it: left to the browser it selects the
/// page behind.
export function selectAllWithin(e: KeyboardEvent<HTMLElement>): void {
  if (e.defaultPrevented) return;
  const inField = (e.target as HTMLElement).closest("input, textarea, [contenteditable]") !== null;
  const { key, metaKey, ctrlKey, altKey, shiftKey } = e;
  if (!selectsAll({ key, metaKey, ctrlKey, altKey, shiftKey, inField })) return;
  e.preventDefault();
  window.getSelection()?.selectAllChildren(e.currentTarget);
}
