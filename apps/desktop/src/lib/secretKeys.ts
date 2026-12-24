import { isTextField } from "@/hooks/useHotkey";
import { IS_MAC } from "@/lib/platform";

/// Every field a passphrase or a secret value is typed into.
export const SECRET_FIELD = "input[data-secret-field], input[type=password]";

/// How long after the last key the reader may still be typing: a pause between
/// characters, or, past an Enter, what was typed ahead of the answer.
const PAUSE = 2000;
const PAUSE_AFTER_ENTER = 500;

/// Typing under way in a secret field: when its last key came, and whether
/// that key was Enter.
export type Typing = { at: number; sent: boolean };

type Key = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"> & { altGraph?: boolean };

/// What a key does to typing: goes on with it, sends it, ends it, or, for a
/// modifier on its own, nothing.
function kindOf(e: Key, mac: boolean): "text" | "send" | "leave" | "none" {
  if (["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock"].includes(e.key)) return "none";
  const command = (e.metaKey || e.ctrlKey) && !e.altGraph;
  if (command) {
    const paste = (mac ? e.metaKey : e.ctrlKey) && !e.altKey && e.key.toLowerCase() === "v";
    return paste ? "text" : "leave";
  }
  if (e.key === "Enter") return "send";
  return e.key.length === 1 || ["Backspace", "Delete", "Dead", "Process", "Unidentified"].includes(e.key) ? "text" : "leave";
}

/// The typing under way after a key at `now`, and whether that key is dropped,
/// as one that goes on with typing whose field has closed is. `where` is a
/// secret field, somewhere else with that field `gone`, or somewhere else the
/// reader moved to.
export function afterKey(
  typing: Typing | null,
  e: Key,
  where: "field" | "gone" | "elsewhere",
  now: number,
  mac = IS_MAC,
): { typing: Typing | null; drop: boolean } {
  const kind = kindOf(e, mac);
  if (kind === "none") return { typing, drop: false };
  if (kind === "leave" || where === "elsewhere") return { typing: null, drop: false };
  const next = { at: now, sent: kind === "send" };
  if (where === "field") return { typing: next, drop: false };
  const live = typing !== null && now - typing.at < (typing.sent ? PAUSE_AFTER_ENTER : PAUSE);
  return live ? { typing: next, drop: true } : { typing: null, drop: false };
}

/// The secret field last focused, which a card's button hands the caret back to.
let recent: HTMLInputElement | null = null;

const secretField = (el: EventTarget | null) =>
  el instanceof HTMLInputElement && el.matches(SECRET_FIELD) ? el : null;

/// Puts the caret back in `form`'s secret field where a press on its button
/// took it: that button is disabled for the try, and focus would go nowhere.
export function keepCaret(form: HTMLElement) {
  const at = secretField(document.activeElement);
  if (at && form.contains(at)) return;
  const field = recent && form.contains(recent) ? recent : [...form.querySelectorAll<HTMLInputElement>(SECRET_FIELD)].pop();
  field?.focus({ preventScroll: true });
}

/// Whether a press on `target` should leave focus in `field`: anywhere on its
/// own card but another text field. A button still gets its click.
function keepsFocus(field: HTMLInputElement, target: EventTarget | null) {
  const card = field.closest("[data-vault-card]") ?? field.form;
  return target instanceof Element && !!card?.contains(target) && !isTextField(target);
}

/// Ends typing in a secret field with that field: a card can close mid-word,
/// answered from another device or by the try before.
export function guardSecretKeys() {
  let typing: Typing | null = null;
  // On `window` in capture, ahead of every other key handler.
  window.addEventListener(
    "keydown",
    (e) => {
      const field = secretField(e.target);
      const gone = !recent?.isConnected || recent.disabled;
      const key = {
        key: e.key,
        metaKey: e.metaKey,
        ctrlKey: e.ctrlKey,
        altKey: e.altKey,
        shiftKey: e.shiftKey,
        altGraph: e.getModifierState("AltGraph"),
      };
      const next = afterKey(typing, key, field ? "field" : gone ? "gone" : "elsewhere", performance.now());
      typing = next.typing;
      if (!next.drop) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    },
    true,
  );
  document.addEventListener("focusin", (e) => {
    const field = secretField(e.target);
    if (field) recent = field;
  });
  document.addEventListener(
    "mousedown",
    (e) => {
      const field = secretField(document.activeElement);
      if (field && keepsFocus(field, e.target)) e.preventDefault();
      // A press anywhere else is the reader moving on.
      else typing = null;
    },
    true,
  );
  // A label focuses its switch as well as pressing it, so the press alone is made.
  document.addEventListener(
    "click",
    (e) => {
      const field = secretField(document.activeElement);
      if (!field || !keepsFocus(field, e.target)) return;
      const control = (e.target as Element).closest("label")?.control;
      if (!control || isTextField(control) || control.contains(e.target as Element)) return;
      e.preventDefault();
      control.click();
    },
    true,
  );
}
