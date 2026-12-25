/// Marks the reply still streaming, for what a reader holds inside it.
export const PREVIEW = "data-reply-preview";

/// How far into `after` the text `lead` reaches, `after` being a later drawing
/// of the message it led up to a place in: a reply that grew, or its committed
/// copy. `null` where that text is gone.
///
/// The space between two blocks is drawn or not from one time to the next, so
/// where the two differ only in that, letters alone are matched.
export function carryOffset(lead: string, after: string): number | null {
  const exact = after.indexOf(lead);
  if (exact >= 0) return exact + lead.length;
  const letters = lead.replace(/\s+/g, "");
  const from = after.replace(/\s+/g, "").indexOf(letters);
  if (from < 0) return null;
  let at = 0;
  for (let left = from + letters.length; left > 0; at++) if (!isSpace(after, at)) left--;
  for (let left = lead.length - lead.trimEnd().length; left > 0 && isSpace(after, at); left--) at++;
  return at;
}

const isSpace = (text: string, at: number) => /\s/.test(text.charAt(at));
