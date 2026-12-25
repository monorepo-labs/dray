/// Splits a prompt into the runs that get a colour — the leading slash command,
/// every `@file` mention, issue tag and URL — and the inline marks a sentence
/// carries: bold, italic, code, strikethrough and links.
///
/// Markdown lives here rather than in the `Markdown` component because a prompt
/// bubble draws *inline* marks only, and there is no way to ask a block parser
/// for that: a heading, a bullet or a fence typed into a prompt has to stay the
/// literal text it was typed as, and a single newline has to stay a newline
/// where markdown would fold it into a paragraph. One scanner also keeps a
/// mention findable beside a mark, which two passes over the same string could
/// not promise.
///
/// One function rather than two, and one place rather than two, because it has
/// two consumers that must not disagree: the composer's editor, and the same
/// text echoed back into the transcript. Colouring a word while typing that goes
/// plain once sent — or the reverse — reads as a bug in whichever surface the
/// reader noticed second.
import { isBotId } from "@/lib/bots";
import { findPromptPaths } from "@/lib/filePath";
import { OPENERS, parseIdentifier } from "@/lib/issue";
import { mentionPath, quotedMentionAt } from "@/lib/mention";
import { parseBotTag, parseSessionTag } from "@/lib/sessionTag";
import { parseSlashCommand } from "@/lib/slash";

export type Segment = {
  kind:
    | "text"
    | "command"
    | "mention"
    | "issue"
    | "session"
    | "bot"
    | "url"
    | "strong"
    | "em"
    | "code"
    | "strike"
    | "link"
    | "path";
  text: string;
  /// What sits between an inline mark's delimiters, for the surface that draws
  /// the mark rather than the markup. `text` keeps the delimiters, which is what
  /// preserves the round trip the composer's editor is built and read back by.
  inner?: string;
  /// Where a markdown link or a URL points — a bare host's carries the scheme
  /// its text leaves out.
  href?: string;
  /// The line a path's locator names. Only on a `path`, whose `inner` is the
  /// file without it and whose `text` keeps it, so the whole reference is one
  /// link and the click can land on the line.
  line?: number;
  /// The session a `session` tag addresses, so a surface drawing the tag does
  /// not have to parse the id back out of the text it is painting.
  sessionId?: string;
  /// The bot a `bot` tag addresses, for the same reason.
  botId?: string;
};

/// A run of a message known to be one file, whatever its name holds.
export type FileClaim = { start: number; segment: Segment };

/// What each run is painted, kept here with the rule that produces it so the
/// composer and the transcript cannot colour the same word differently. Plain
/// text takes no class at all — it inherits, which is what lets the composer's
/// box and the message bubble sit on different backgrounds.
export const SEGMENT_COLOR: Record<Segment["kind"], string> = {
  text: "",
  command: "text-accent-command",
  mention: "text-accent-mention",
  issue: "text-accent-issue",
  session: "text-accent-session",
  // A bot is another agent the reader can reach, as a session is.
  bot: "text-accent-session",
  // Underlined and nothing else: a URL is already its own colour of word,
  // and it must read the same in the composer, where it is only text. The
  // decoration follows the *text* rather than naming a page token, since the
  // bubble is the one surface a palette repaints under itself — Default's light
  // block fills it with `--primary` — and `--muted-foreground` there is a dark
  // grey rule drawn under white text.
  url: "underline decoration-current/60 underline-offset-2",
  // An inline mark takes no class here, and that is the rule rather than an
  // omission: the composer shows a mark as the text that was typed, delimiters
  // and all, since it reads its value back off those characters. The transcript
  // draws the mark and drops the delimiters, the same divergence `splitMention`
  // already makes.
  strong: "",
  em: "",
  code: "",
  strike: "",
  link: "",
  // A bare path is the same thing a mention is — a file to open — so it takes
  // the same colour rather than inventing a second one for one idea.
  path: "text-accent-mention",
};

/// Punctuation a sentence puts after a URL, not in it. A closing paren stays
/// only where the URL opened one, as Wikipedia's do.
const URL_TAIL = /[.,;:!?'"»›]+$/;

/// A bare host in prose — `drayhq.com/docs`, `localhost:3000` — with no scheme
/// in front of it.
///
/// The TLD list is the guess, and it is short on purpose: a file name is the
/// false positive, so every TLD that is also a common extension is left out
/// (`md`, `rs`, `py`, `sh`, `so`, `app`, `ts`, `js`, `in`). A miss costs one plain
/// word; a hit on `README.md` costs a link to a stranger's site. Localhost and
/// a bare IP need a port, or the word "localhost" in a sentence would link.
/// Not after `/`, `@`, `.` or a word character, so a path segment or an email
/// is never cut in half — and not before `.` and a word character either, or
/// `config.dev.ts` links its first half.
const BARE_URL =
  /(?<![\w@./:-])(?:(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+(?:com|org|net|io|dev|ai|co|me|gg|xyz|info|edu|gov|uk|de|fr|jp|ca|au)(?::\d{2,5})?|(?:localhost|\d{1,3}(?:\.\d{1,3}){3}):\d{2,5})(?![\w-]|\.\w)(?:[/?#][^\s<>]*)?/gi;

/// The same rule anchored at one index, for the scanner below.
const BARE_URL_AT = new RegExp(BARE_URL.source, "iy");

type Url = { text: string; href: string };

/// A bare host with the scheme it opens under: `http` for a local address,
/// which serves none of them over TLS, `https` for the rest. An address, not
/// any host with a leading digit: `1password.com` is a site.
function bareUrl(match: string): Url {
  const text = trimUrlTail(match);
  const local = /^(?:localhost|\d{1,3}(?:\.\d{1,3}){3}):/i.test(text);
  return { text, href: `${local ? "http" : "https"}://${text}` };
}

export type BareUrl = { start: number; end: number; href: string };

/// Every bare host in `text`.
export function findBareUrls(text: string): BareUrl[] {
  return [...text.matchAll(BARE_URL)].map((m) => {
    const { text: url, href } = bareUrl(m[0]);
    return { start: m.index, end: m.index + url.length, href };
  });
}

/// The URL a run starting at `text[i]` holds, or `null`: an `http(s)://` one
/// read to the next space, or a bare host by [BARE_URL]'s rule.
function urlAt(text: string, i: number): Url | null {
  if (/^https?:\/\/\S/i.test(text.slice(i, i + 9))) {
    let end = i;
    while (end < text.length && !SPACE.test(text[end])) end += 1;
    const url = trimUrlTail(text.slice(i, end));
    return { text: url, href: url };
  }
  BARE_URL_AT.lastIndex = i;
  const match = BARE_URL_AT.exec(text);
  return match ? bareUrl(match[0]) : null;
}

/// `url` without the sentence punctuation after it, and without a closing paren
/// it never opened.
function trimUrlTail(url: string): string {
  let out = url;
  // Both strips until neither bites: `docs.)` loses its paren and then has a
  // dot to lose, which one pass in either order leaves behind.
  for (;;) {
    const before = out;
    out = out.replace(URL_TAIL, "");
    while (out.endsWith(")") && (out.match(/\(/g) ?? []).length < (out.match(/\)/g) ?? []).length) {
      out = out.slice(0, -1);
    }
    if (out === before) return out;
  }
}

/// A mention split into the part worth reading and the part that is only there
/// to disambiguate it.
///
/// The transcript draws `name` alone — a deep path is most of a line and says
/// little the filename doesn't — and so does the composer's chip, which keeps
/// the whole run in `data-tag`. A queued prompt dims `dir` instead and keeps
/// every character.
///
/// `dir` keeps the leading `@` and the trailing slash, so `dir + name` is the
/// segment back exactly, bar the quotes round a path holding a space.
export function splitMention(mention: string): { dir: string; name: string } {
  const text = `@${mentionPath(mention)}`;
  const cut = text.lastIndexOf("/");
  if (cut === -1) return { dir: "@", name: text.slice(1) };

  return { dir: text.slice(0, cut + 1), name: text.slice(cut + 1) };
}

/// A literal `\n` — the backslash and the letter, not a line break — turned
/// into the break it was meant to be.
///
/// A **render** concern, and the composer must never reach it: what the reader
/// typed is what the box has to keep holding, and a break drawn there reads
/// back as a newline nobody typed.
///
/// The sender is why this exists. An agent relaying through `dray send` writes
/// its message inside a shell string, where `\n` is left uninterpreted, so the
/// two characters arrive verbatim and the whole report drew as one paragraph.
/// Applied before anything is segmented, so a mark cannot span the break and a
/// path scan sees the same whitespace the reader does.
export function withLineBreaks(text: string): string {
  return text.replace(/\\n/g, "\n");
}

/// An issue tag and the title written after it, joined into one run.
///
/// **Nothing closes an issue tag's title, so the scanner cannot find its end.**
/// `issueTag` writes `#DRA-53 Some title` and the sentence carries straight on
/// from there — unlike a session tag, which `(uuid)` closes and which is matched
/// by shape. So the end has to come from whoever knows the title, and the two
/// surfaces know it differently: the composer remembers what its picker wrote,
/// while the transcript has the prompt's own `IssueRef`s, which are persisted
/// and so survive a restart. Hence `titleOf` rather than one lookup baked in.
///
/// A pass over the finished segments for `withPaths`'s first reason — there is
/// nothing to key on mid-scan — and `inner` keeps the `#DRA-53` half so a
/// surface can still draw the identifier if it wants it.
///
/// The title is checked against the text rather than trusted, so a title the
/// reader has since edited stops being claimed and the tag falls back to naming
/// itself.
export function withIssueTitles(
  segments: Segment[],
  titleOf: (identifier: string) => string | null,
): Segment[] {
  const out: Segment[] = [];

  for (let i = 0; i < segments.length; i += 1) {
    const segment = segments[i];
    const after = segments[i + 1];

    if (segment.kind !== "issue" || after?.kind !== "text") {
      out.push(segment);
      continue;
    }

    const title = titleOf(segment.text.slice(1));
    // What would be left of the run the title came off the front of.
    const rest = title ? after.text.slice(title.length + 1) : "";

    // **The title has to end where the text does.** A prefix match alone splits
    // a word: an issue titled `Fix` turns a hand-typed `#DRA-1 Fixed the login`
    // into a `#Fix` tag with `ed the login` beside it. The tag as this app
    // writes it is always followed by a space or by the end of the prompt, so
    // demanding a boundary costs nothing real and is what makes a *coincidence*
    // stop counting as a match.
    if (!title || !after.text.startsWith(` ${title}`) || /^[\w-]/.test(rest)) {
      out.push(segment);
      continue;
    }

    out.push({ ...segment, text: `${segment.text} ${title}`, inner: segment.text });

    // Dropped entirely where the tag ended the prompt, or the walk gains an
    // empty run.
    if (rest) out.push({ ...after, text: rest });

    i += 1;
  }

  return out;
}

/// The face an issue chip or tag shows: the `#`, then the title where one was
/// joined on, else the identifier it already was.
export function issueFace(segment: Segment): string {
  if (!segment.inner) return segment.text;

  return `#${segment.text.slice(segment.inner.length + 1)}`;
}

/// The same runs with every bare path in the plain text pulled out as its own.
///
/// A pass over the finished segments rather than another case in the scanner,
/// for two reasons. A path has no opening character to key on — it is known by
/// its shape, which `findPromptPaths` decides — and this must not reach the
/// composer, where a path colouring itself mid-word while the reader is still
/// typing it is noise rather than help.
///
/// Only `text` runs are searched, so a path already inside a mention, a URL or
/// a code span is left exactly where it is. Slices come off the run itself
/// rather than from the match's own `path`, which is what keeps the round trip
/// exact even where the two differ — and they do wherever a locator is on: the
/// run keeps `:12`, the path in `inner` does not.
export function withPaths(segments: Segment[]): Segment[] {
  const out: Segment[] = [];

  for (const segment of segments) {
    if (segment.kind !== "text") {
      out.push(segment);
      continue;
    }

    let at = 0;
    for (const { start, end, path, line } of findPromptPaths(segment.text)) {
      if (start > at) out.push({ kind: "text", text: segment.text.slice(at, start) });
      out.push({ kind: "path", text: segment.text.slice(start, end), inner: path, line });
      at = end;
    }

    if (at < segment.text.length) out.push({ kind: "text", text: segment.text.slice(at) });
  }

  return out;
}

const SPACE = /\s/;
const WORD = /[\p{L}\p{N}]/u;

/// Every character that could open an inline mark, so the scanner skips the
/// ordinary ones in a single test.
const MARK_OPENERS = new Set(["*", "_", "~", "`", "["]);

/// What the scanner has already proved absent, keyed by the delimiter it looked
/// for and holding the index its failed search reached.
///
/// Every one of these searches runs forward to the end of the line or the end of
/// the text, so a search that found nothing before that point cannot be helped
/// by starting later — a later opener's span is a subset of the one that already
/// failed. Without the memo each unpaired opener re-scans the whole remainder:
/// 72k characters shaped as `*a *a *a` took 8.1s, and this runs on every
/// keystroke in the composer.
type Exhausted = Map<string, number>;

/// Where the line holding `from` ends, which is how far a mark may reach.
function lineEnd(text: string, from: number): number {
  const nl = text.indexOf("\n", from);
  return nl === -1 ? text.length : nl;
}

/// One matched mark: where its text starts, and where that text and the whole
/// run end.
type Pair = { kind: Segment["kind"]; from: number; to: number; end: number };

/// The openers a closing run of each length can take. Never one symbol of a
/// pair, so `**2*3**` and `**Use *args here**` are bold to their end.
const TAKES: Record<number, number[]> = { 1: [1, 3], 2: [2, 3], 3: [1, 2, 3] };

/// Every bold, italic and strikethrough in `text`, keyed by where each starts.
///
/// One pass, each closer taking the nearest opener of its own symbol, which is
/// markdown's own rule and what puts a mark inside another of its kind:
/// `**a **b** c**`. Whatever opened in between and never closed stays text.
///
/// Written to under-match. A closer cannot follow a space, since `a * b * c` is
/// arithmetic, and an opener has to start a word, or `snake_case_name` is an
/// italic. A mark cannot cross a line: an unpaired `*` would otherwise reach
/// down the message and emphasize half of it.
function markPairs(text: string): Map<number, Pair> {
  const pairs = new Map<number, Pair>();
  const links: Exhausted = new Map();
  let open: { char: string; at: number; count: number }[] = [];
  // How many runs of each symbol and length are open, so a closer with none to
  // take looks no further.
  let waiting: Record<string, number> = {};
  const wait = (char: string, count: number, by: number) => {
    waiting[char + count] = (waiting[char + count] ?? 0) + by;
  };
  let nextTick = -1;
  let stop = -1;
  // Whether nothing but quotes and symbols stand between here and the space or
  // bracket before the word, so a run here is at its start and not its end.
  let fresh = true;

  for (let j = 0; j < text.length; j += 1) {
    const char = text[j];
    if (char === "\n") {
      open = [];
      waiting = {};
      fresh = true;
      continue;
    }
    if (!MARK_OPENERS.has(char)) {
      if (SPACE.test(char) || char === "(") fresh = true;
      else if (char !== '"' && char !== "'") fresh = false;
      continue;
    }

    const previous = j > 0 ? text[j - 1] : " ";
    const startsWord = SPACE.test(previous) || OPENERS.includes(previous) || "*_~".includes(previous);

    // Nothing inside a code span or a link closes a mark around it.
    if (char === "`") {
      fresh = false;
      if (!startsWord) continue;
      if (nextTick <= j) nextTick = text.indexOf("`", j + 1);
      if (nextTick === -1) nextTick = text.length;
      if (stop < j) stop = lineEnd(text, j);
      if (nextTick > j + 1 && nextTick < stop) j = nextTick;
      continue;
    }
    if (char === "[") {
      const link = startsWord ? linkAt(text, j, links) : null;
      if (link) j += link.text.length - 1;
      fresh = !link;
      continue;
    }

    const at = j;
    while (text[j + 1] === char) j += 1;
    let count = j + 1 - at;
    if (char === "~" ? count !== 2 : count > 3) continue;

    const next = text[j + 1] ?? " ";
    const opens = startsWord && !SPACE.test(next);
    // At a word's start a run only opens, unless no word follows: `**use [**.`
    // Bounded, so text without a space is not read again at every run.
    const word = fresh && opens && /^\S*?[\p{L}\p{N}*_~]/u.test(text.slice(j + 1, j + 40));
    const closes = !SPACE.test(previous) && !word && !(char === "_" && WORD.test(next));

    let matched = false;
    while (closes && count > 0) {
      let takes = TAKES[count];
      if (!takes.some((n) => waiting[char + n] > 0)) {
        // Two singles closed at once, as in `*a *b**`.
        if (count !== 2 || opens || WORD.test(next) || !(waiting[char + 1] > 1)) break;
        takes = [1];
      }
      matched = true;
      let opener = open[open.length - 1];
      while (opener.char !== char || !takes.includes(opener.count)) {
        wait(opener.char, opener.count, -1);
        open.pop();
        opener = open[open.length - 1];
      }
      const used = Math.min(opener.count, count, 2);
      wait(char, opener.count, -1);
      opener.count -= used;
      const start = opener.at + opener.count;
      const to = j + 1 - count;
      pairs.set(start, {
        kind: char === "~" ? "strike" : used === 2 ? "strong" : "em",
        from: start + used,
        to,
        end: to + used,
      });
      count -= used;
      if (opener.count === 0) open.pop();
      else wait(char, opener.count, 1);
    }

    if (opens && !matched) {
      open.push({ char, at, count });
      wait(char, count, 1);
    }
  }

  return pairs;
}

/// The inline mark opening at `text[i]`, or `null`.
///
/// Only what a sentence holds — emphasis, code, strikethrough, links. A block
/// construct is deliberately not read: a heading, a bullet or a fence stays the
/// literal text it was typed as, because a prompt is one person's sentence and
/// the bubble drawing it is not a document.
function inlineAt(
  text: string,
  i: number,
  exhausted: Exhausted,
  pairs?: ReadonlyMap<number, Pair>,
): Segment | null {
  const pair = pairs?.get(i);
  if (pair) return { kind: pair.kind, text: text.slice(i, pair.end), inner: text.slice(pair.from, pair.to) };

  // Must open a word, the rule an issue tag already takes.
  const previous = i > 0 ? text[i - 1] : " ";
  if (!SPACE.test(previous) && !OPENERS.includes(previous)) return null;

  if (text[i] === "`") {
    if (i < (exhausted.get("`") ?? -1)) return null;

    // A single-backtick span only, which is also what keeps a fence literal:
    // the ``` opening one closes against its own second backtick and is
    // refused for holding nothing.
    const close = text.indexOf("`", i + 1);
    if (close === -1) {
      exhausted.set("`", text.length);
      return null;
    }
    if (close === i + 1) return null;

    const inner = text.slice(i + 1, close);
    if (inner.includes("\n")) return null;

    return { kind: "code", text: text.slice(i, close + 1), inner };
  }

  if (text[i] === "[") return linkAt(text, i, exhausted);

  return null;
}

/// The `[label](href)` opening at `text[i]`, or `null`.
///
/// `http(s)` only, the bar `urlAt` holds: a link is a thing that opens in a
/// browser, so a `mailto:` or a relative path stays the text it was typed as
/// rather than becoming a button that goes nowhere.
function linkAt(text: string, i: number, exhausted: Exhausted): Segment | null {
  if (i < (exhausted.get("]") ?? -1)) return null;

  // A link does not span a line, so the label is looked for on this one only.
  // That bound is also what makes the memo below sound: every rejection past it
  // is settled by the label and the href, and an opener sharing this line
  // resolves both to exactly the same pair.
  //
  // Testing the *run* for a break instead was the bug this replaces. That test
  // reads `i`, so caching it suppressed the openers between here and the label
  // — whose runs are shorter and may hold no break at all — and
  // `[bad⏎newline [good](https://example.com)` lost its real link.
  //
  // Scanned by hand rather than with `indexOf` and a bound checked after: the
  // built-in reads the whole remaining text before answering, so a message of
  // unclosed openers on their own lines stayed quadratic while the argument
  // above claimed otherwise. One line's worth of work per line, and the memo
  // below covers the rest of that line.
  const bound = lineEnd(text, i);

  let label = -1;
  for (let j = i + 1; j < bound; j += 1) {
    if (text[j] === "]") {
      label = j;
      break;
    }
  }

  if (label === -1) {
    exhausted.set("]", bound);
    return null;
  }

  const spent = () => {
    exhausted.set("]", label + 1);
    return null;
  };

  if (text[label + 1] !== "(") return spent();

  const close = hrefEnd(text, label + 2);
  if (close === -1 || close === label + 2) return spent();

  const href = text.slice(label + 2, close);
  if (!/^https?:\/\//i.test(href)) return spent();

  // Last, and never memoized: the empty label is the one test that reads the
  // opener's own position rather than the label and href both.
  if (label === i + 1) return null;

  return {
    kind: "link",
    text: text.slice(i, close + 1),
    inner: text.slice(i + 1, label),
    href,
  };
}

/// The `)` closing an href opened at `from`, or `-1`.
///
/// Parens inside the URL are balanced rather than stopped at, the same reading
/// `urlAt` takes of a bare one: Wikipedia's own links carry a pair, and stopping
/// at the first `)` links to a truncated URL while leaving the rest as prose —
/// a wrong link that looks exactly like a right one.
function hrefEnd(text: string, from: number): number {
  let depth = 0;

  for (let j = from; j < text.length; j += 1) {
    const c = text[j];
    if (c === "\n") return -1;
    if (c === "(") depth += 1;
    else if (c === ")") {
      if (depth === 0) return j;
      depth -= 1;
    }
  }

  return -1;
}

/// The runs of `text` in order. Concatenating them returns `text` exactly —
/// which is what lets the composer build its editor from them and read the same
/// string back.
///
/// `inline` names the commands a `/` after whitespace may be, from
/// `inlineCommands`: without the list a mid-text `/login` route and a `/pirate`
/// skill look the same, and only the list says which the agent will run.
///
/// `claims` are runs already known to be files, in order ([sentFiles.ts]):
/// taken whole, since a name with spaces can't be told from prose by its shape.
///
/// [sentFiles.ts]: ./sentFiles.ts
export function highlightSegments(
  text: string,
  inline?: ReadonlySet<string>,
  claims: readonly FileClaim[] = [],
): Segment[] {
  const segments: Segment[] = [];
  // Per call, not module-level: it describes this string and nothing else.
  const exhausted: Exhausted = new Map();
  let pairs: Map<number, Pair> | undefined;
  let plainFrom = 0;
  let i = 0;

  // Any command is matched at the start, by the same parse the transcript and
  // the picker use. Mid-text, only a name in `inline` is one (see below).
  // Blank lines before it still count as the start, as the picker counts them:
  // the send trims them, so the agent gets it as a leading command (#2214).
  const lead = text.length - text.trimStart().length;
  const command = parseSlashCommand(text.slice(lead));
  if (command) {
    if (lead) segments.push({ kind: "text", text: text.slice(0, lead) });
    segments.push({ kind: "command", text: `/${command.name}` });
    i = lead + command.name.length + 1;
    plainFrom = i;
  }

  for (; i < text.length; i += 1) {
    const claim = claims.find((c) => c.start === i);
    if (claim) {
      if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
      segments.push(claim.segment);
      plainFrom = i + claim.segment.text.length;
      i = plainFrom - 1;
      continue;
    }
    const opener = text[i];
    const url =
      /[a-z0-9]/i.test(opener) && (i === 0 || SPACE.test(text[i - 1]) || OPENERS.includes(text[i - 1]))
        ? urlAt(text, i)
        : null;
    if (url) {
      if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
      segments.push({ kind: "url", text: url.text, href: url.href });
      plainFrom = i + url.text.length;
      i = plainFrom - 1;
      continue;
    }
    if (opener === "/" && inline?.size && i > 0 && SPACE.test(text[i - 1])) {
      let end = i + 1;
      while (end < text.length && !SPACE.test(text[end])) end += 1;
      if (inline.has(text.slice(i + 1, end))) {
        if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
        segments.push({ kind: "command", text: text.slice(i, end) });
        plainFrom = end;
        i = end - 1;
        continue;
      }
    }
    if (MARK_OPENERS.has(opener)) {
      if (opener !== "`" && opener !== "[") pairs ??= markPairs(text);
      const mark = inlineAt(text, i, exhausted, pairs);
      if (!mark) continue;

      if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
      segments.push(mark);
      plainFrom = i + mark.text.length;
      i = plainFrom - 1;
      continue;
    }

    // A session tag holds spaces, so it is the one run here matched by shape
    // rather than walked to the next whitespace: the title is the reader's own
    // words and the id that closes it is what makes the whole thing one thing.
    // `inner` is the title half, which is what the transcript draws — the id is
    // an address, and a reader who wanted to read one would not have picked
    // from a menu.
    if (opener === "&" && (i === 0 || SPACE.test(text[i - 1]))) {
      const tag = parseSessionTag(text, i);
      if (!tag) continue;

      if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
      segments.push({ kind: "session", text: tag.text, inner: tag.head, sessionId: tag.id });
      plainFrom = i + tag.text.length;
      i = plainFrom - 1;
      continue;
    }

    // A bot tag is the same shape behind `@`, so it is tried before the `@`
    // falls through to being read as a file mention. Only a known bot's id
    // counts, or `@README.md (some id)` in a task's chat would lose its file.
    if (opener === "@" && (i === 0 || SPACE.test(text[i - 1]))) {
      const tag = parseBotTag(text, i);
      if (tag && isBotId(tag.id)) {
        if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
        segments.push({ kind: "bot", text: tag.text, inner: tag.head, botId: tag.id });
        plainFrom = i + tag.text.length;
        i = plainFrom - 1;
        continue;
      }
    }

    if (opener !== "@" && opener !== "#") continue;
    // Must open a word, which is what keeps an email address and a `#fff`
    // colour plain. Note this also holds at `i === plainFrom` right after a
    // command, where the previous character is the last of the command name
    // rather than a space.
    //
    // Bracketing punctuation counts as opening one — `(#DRA-53)` is a tag in a
    // sentence — and only for a tag, because that is the rule the backend
    // links by. A mention is left as strict as it was: the CLI parses `@path`
    // out of the prompt itself, so widening it here would paint mentions the
    // harness will not read.
    //
    // The brackets have to open the word themselves. Rust trims them off the
    // front of a whitespace token and nowhere else, so `call(#DRA-53)` links
    // nothing and must not be painted as if it did.
    const previous = i > 0 ? text[i - 1] : " ";
    let before = i - 1;
    if (opener === "#") while (before >= 0 && OPENERS.includes(text[before])) before -= 1;
    const opensWord = SPACE.test(previous) || before < 0 || SPACE.test(text[before]);
    if (!opensWord) continue;

    let end = i + 1;
    const quoted = opener === "@" ? quotedMentionAt(text, i) : null;
    // Its close still to be typed, or just deleted: a chip for the first word
    // alone would leave the rest of the name behind it as prose.
    if (opener === "@" && text[i + 1] === '"' && !quoted) continue;
    if (quoted) end = i + quoted.length;
    else while (end < text.length && !SPACE.test(text[end])) end += 1;

    // A lone `@` is someone starting to type, not a mention. Left plain so the
    // colour arrives with the path rather than flashing on the `@` itself.
    if (end === i + 1) continue;

    let kind: Segment["kind"];
    let stop = end;

    if (opener === "@") {
      kind = "mention";
    } else {
      // A tag is coloured only where it is a real identifier, because that is
      // exactly what will be linked — `#fff` at the start of a line, or a
      // markdown heading's word, must read as the prose they are. The scan
      // stops at the number's end rather than the token's, so the comma in
      // `#DRA-53,` stays plain like the sentence it belongs to.
      const identifier = parseIdentifier(text.slice(i + 1, end));
      if (!identifier) continue;

      kind = "issue";
      stop = i + 1 + identifier.length;
    }

    if (i > plainFrom) segments.push({ kind: "text", text: text.slice(plainFrom, i) });
    segments.push({ kind, text: text.slice(i, stop) });

    plainFrom = stop;
    i = stop - 1;
  }

  if (plainFrom < text.length) {
    segments.push({ kind: "text", text: text.slice(plainFrom) });
  }

  return segments;
}
