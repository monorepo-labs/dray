/// Where the composer's `@` file picker opens, and how a pick lands back in the
/// text.
///
/// The sibling of [slash.ts], which finds its token the same way: a mention is a
/// word inside a sentence, appears any number of times, and has to be told apart
/// from the `@` in an email address. So the caret finds its own token rather
/// than the token being found once up front.
///
/// [slash.ts]: ./slash.ts

/// The mention token the caret is sitting in.
///
/// The span is returned rather than just the query because [`applyMention`]
/// needs to know what to replace — a mention can be anywhere in the line, so
/// unlike a command there is no "from the start" to rewrite from.
type MentionSpan = {
  start: number;
  end: number;
  /// Everything after the `@`, up to the end of the token — not up to the
  /// caret. Backing up to fix a typo mid-path filters on the corrected whole,
  /// which is what makes the correction visible in the list.
  query: string;
};

/// Whitespace ends a bare mention. A path holding one is quoted, `@"my file.ts"`,
/// which Claude Code reads whole.
const SPACE = /\s/;

/// A quoted mention. `\"` is Dray's own spelling of a quote inside the name:
/// Claude Code expands no such mention, and the model still reads the path.
const QUOTED = /@"((?:\\"|[^"\n])+)"/y;

/// `path` as a mention. Quoted where Claude Code's bare `@\S+\b` would stop
/// short of its end (measured on 2.1.354).
export function mentionOf(path: string): string {
  if (/^[^"\s]\S*$/.test(path) && /[\w/]$/.test(path)) return `@${path}`;
  return `@"${path.replace(/"/g, '\\"')}"`;
}

/// The quoted mention opening at `at`, or `null`.
export function quotedMentionAt(text: string, at: number): string | null {
  QUOTED.lastIndex = at;
  return QUOTED.exec(text)?.[0] ?? null;
}

/// The path a mention names, its `@` and quotes off.
export function mentionPath(mention: string): string {
  return quotedMentionAt(mention, 0) === mention
    ? mention.slice(2, -1).replace(/\\"/g, '"')
    : mention.slice(1);
}

/// The quoted mention the caret is inside, closed or still being typed.
function quotedSpan(text: string, caret: number): MentionSpan | null {
  const line = text.lastIndexOf("\n", caret - 1) + 1;
  for (let start = text.indexOf('@"', line); start !== -1 && start < caret; start = text.indexOf('@"', start + 1)) {
    if (start > 0 && !SPACE.test(text[start - 1])) continue;
    const closed = quotedMentionAt(text, start);
    const end = closed ? start + closed.length : caret;
    if (end < caret) {
      start = end - 1;
      continue;
    }
    return { start, end, query: closed ? mentionPath(closed) : text.slice(start + 2, end).replace(/\\"/g, '"') };
  }
  return null;
}

/// The mention being typed, or `null` when the caret isn't in one.
export function mentionSpan(text: string, caret: number): MentionSpan | null {
  // A caret before the `@` is not inside the mention yet, and at 0 there is no
  // token behind it to be in.
  if (caret < 1 || caret > text.length) return null;

  const quoted = quotedSpan(text, caret);
  if (quoted) return quoted;

  let start = caret;
  while (start > 0 && !SPACE.test(text[start - 1])) start -= 1;

  // The walk stops at whitespace or the start of the line, so reaching an `@`
  // here proves it opens a word. That is the whole email guard: in
  // `me@example.com` the walk runs past the `@` to the `m` and fails this test.
  if (text[start] !== "@") return null;

  let end = caret;
  while (end < text.length && !SPACE.test(text[end])) end += 1;

  return { start, end, query: text.slice(start + 1, end) };
}

/// Replaces the mention being typed with `path`.
///
/// Always leaves exactly one space after it, reusing the one already there when
/// the mention has text behind it. Two mentions run together would parse as one
/// token, so this separator is load-bearing rather than cosmetic.
export function applyMention(
  text: string,
  span: MentionSpan,
  path: string,
): { text: string; caret: number } {
  const head = `${text.slice(0, span.start)}${mentionOf(path)}`;
  const tail = text.slice(span.end);

  return {
    text: head + (tail.startsWith(" ") ? tail : ` ${tail}`),
    caret: head.length + 1,
  };
}
