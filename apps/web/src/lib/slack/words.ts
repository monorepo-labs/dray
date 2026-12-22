/// Words out of Slack, as an agent should read them.

/// Slack's markup undone. `names` says what to call a person by their Slack id.
export function plain(text: string, names: (user: string) => string): string {
  return text
    .replace(/<([^<>]*)>/g, (_, inside: string) => {
      const bar = inside.indexOf("|");
      const target = bar < 0 ? inside : inside.slice(0, bar);
      const label = bar < 0 ? null : inside.slice(bar + 1);
      if (target.startsWith("@")) return `@${names(target.slice(1))}`;
      if (target.startsWith("#")) return label ? `#${label}` : target;
      if (target.startsWith("!")) return `@${(label ?? target.slice(1)).replace(/^@/, "")}`;
      return label && !target.endsWith(label) ? `${label} (${target})` : target;
    })
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&")
    .trim();
}

/// Text put inside Slack's own markup, where these three are special.
export function escape(text: string): string {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

/// A Slack message, the parts used here.
export type SlackMessage = {
  ts?: string;
  user?: string;
  bot_id?: string;
  subtype?: string;
  username?: string;
  text?: string;
  files?: unknown[];
  attachments?: { title?: string; text?: string; fallback?: string }[];
};

/// What a message says. An alert from another app often has its words in
/// attachments alone.
export function wordsOf(message: SlackMessage): string {
  const attached = (message.attachments ?? []).map((a) => [a.title, a.text].filter(Boolean).join("\n") || a.fallback || "");
  return [message.text ?? "", ...attached].filter((t) => t.trim()).join("\n");
}

/// People in a thread by name: whoever asked by their Dray name, and anyone
/// else by a letter, since the app has no permission to look a name up.
export function namer(known: Record<string, string>): (user: string) => string {
  const names = new Map(Object.entries(known));
  let others = 0;
  return (user) => {
    const held = names.get(user);
    if (held) return held;
    const at = others++;
    const letter = String.fromCharCode(65 + (at % 26)) + (at >= 26 ? Math.floor(at / 26) : "");
    names.set(user, `Person ${letter}`);
    return `Person ${letter}`;
  };
}
