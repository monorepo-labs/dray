import { describe, expect, it } from "vitest";

import {
  applyCommand,
  commandSource,
  filterCommands,
  groupCommands,
  inlineCommands,
  parseSlashCommand,
  slashSpan,
  usedInline,
} from "./slash";
import type { SlashCommand } from "@/types/events";

function command(
  name: string,
  description = "",
  aliases: string[] = [],
): SlashCommand {
  return { name, description, argumentHint: "", aliases };
}

describe("slashSpan", () => {
  const query = (text: string, caret: number) => slashSpan(text, caret)?.query ?? null;

  it("opens on a leading slash and tracks what follows it", () => {
    expect(query("/", 1)).toBe("");
    expect(query("/rev", 4)).toBe("rev");
    expect(slashSpan("/rev", 4)).toEqual({ start: 0, end: 4, query: "rev" });
  });

  it("opens on a slash after a space, between two words or at the end", () => {
    expect(slashSpan("run /rev", 8)).toEqual({ start: 4, end: 8, query: "rev" });
    expect(slashSpan("run /rev on this", 8)).toEqual({ start: 4, end: 8, query: "rev" });
    expect(query("run /", 5)).toBe("");
  });

  it("opens on a slash at the start of a new line", () => {
    expect(slashSpan("first line\n/rev", 15)).toEqual({ start: 11, end: 15, query: "rev" });
  });

  /// A slash inside a word is a URL, a path, a fraction or a date. Firing there
  /// would put a picker over most sentences that mention a file.
  it("stays shut for a slash inside a word", () => {
    expect(query("see https://drayhq.com/docs", 27)).toBeNull();
    expect(query("see https://drayhq.com/", 23)).toBeNull();
    expect(query("look at src/lib", 15)).toBeNull();
    expect(query("look at src/", 12)).toBeNull();
    expect(query("open ~/x/y", 10)).toBeNull();
    expect(query("about 1/2", 9)).toBeNull();
    expect(query("on 12/08", 8)).toBeNull();
  });

  /// A word opening with a slash is still a path once it holds a second one.
  it("stays shut for an absolute path", () => {
    expect(query("look at /usr/bin", 16)).toBeNull();
    expect(query("/usr/bin", 8)).toBeNull();
  });

  /// The command is settled once a space is typed, so the picker gets out of
  /// the way of the arguments.
  it("closes once the caret moves into the arguments", () => {
    expect(query("/review the diff", 16)).toBeNull();
    expect(query("/review ", 8)).toBeNull();
    expect(query("run /review ", 12)).toBeNull();
  });

  /// Backspacing into the name to fix it has to reopen the picker, which is
  /// what makes this caret-based rather than "the text has no space in it".
  it("reopens when the caret goes back into the name", () => {
    expect(query("/review the diff", 7)).toBe("review");
    expect(query("/review the diff", 4)).toBe("review");
    expect(query("run /review the diff", 7)).toBe("review");
  });

  it("ignores a caret sitting before the slash", () => {
    expect(query("/rev", 0)).toBeNull();
    expect(query("run /rev", 4)).toBeNull();
  });
});

describe("inlineCommands", () => {
  const commands = [
    command("compact", "Free up context"),
    command("dataviz", "Chart guidance"),
    command("kiwi", "Prints a code (project)"),
    command("caveman", "Talk less (user)"),
    command("railway:deploy", "Deploy to Railway"),
  ];

  /// The Skill tool runs installed skills and commands, not Claude Code's own
  /// built-ins, and the wire cannot tell its bundled skills from those.
  it("offers Claude Code's installed commands and none of its own", () => {
    expect(inlineCommands(commands, "claude_code").map((c) => c.name)).toEqual([
      "kiwi",
      "caveman",
      "railway:deploy",
    ]);
  });

  /// Every other agent expands only a leading command.
  it("offers nothing on an agent that only expands a leading command", () => {
    expect(inlineCommands(commands, "pi")).toEqual([]);
    expect(inlineCommands(commands, "codex")).toEqual([]);
    expect(inlineCommands(commands, undefined)).toEqual([]);
  });
});

describe("filterCommands", () => {
  const commands = [
    command("compact", "Free up context"),
    command("clear", "Start a new session", ["reset", "new"]),
    command("railway:deploy", "Deploy to Railway"),
    command("usage", "Show plan limits"),
    command("cost", "Token usage for this session"),
    command("model", "Set the AI model for Claude Code"),
  ];

  /// Stable sort plus an all-equal score means the CLI's own ordering survives,
  /// which is what groups user commands ahead of built-ins.
  it("keeps the given order when nothing is typed", () => {
    expect(filterCommands(commands, "").map((c) => c.name)).toEqual([
      "compact",
      "clear",
      "railway:deploy",
      "usage",
      "cost",
      "model",
    ]);
  });

  /// `/cost` describes itself as token usage, so a bare "usage" matches both —
  /// the one *named* it has to win, or typing a command's exact name can still
  /// leave something else selected.
  it("puts a name prefix ahead of a description mention", () => {
    expect(filterCommands(commands, "usage").map((c) => c.name)).toEqual(["usage", "cost"]);
  });

  it("finds a command by its alias", () => {
    expect(filterCommands(commands, "reset").map((c) => c.name)).toEqual(["clear"]);
  });

  /// A namespaced command is most often remembered by its bare half — nobody
  /// types the plugin name first.
  it("finds a namespaced command by its bare half", () => {
    expect(filterCommands(commands, "deploy").map((c) => c.name)).toEqual(["railway:deploy"]);
  });

  it("drops what matches nothing", () => {
    expect(filterCommands(commands, "zzz")).toEqual([]);
  });

  it("is case-insensitive", () => {
    expect(filterCommands(commands, "COMPACT").map((c) => c.name)).toEqual(["compact"]);
  });
});

describe("commandSource", () => {
  /// Verbatim shapes from a real `initialize` payload — the classification is
  /// only as good as these strings, so they are copied rather than invented.
  it("reads the two signals the payload actually carries", () => {
    expect(commandSource(command("railway:deploy", "Deploy to Railway"))).toBe("plugin");
    expect(commandSource(command("supalytics", "Query web analytics. (user)"))).toBe("user");
    expect(commandSource(command("review", "Pre-landing PR review. (gstack) (user)"))).toBe("user");
    expect(commandSource(command("compact", "Free up context by summarizing"))).toBe("harness");
  });

  /// A bundled skill is indistinguishable from a built-in and is meant to be:
  /// neither was installed by anyone, so both read as "came with Claude Code".
  it("files a bundled skill with the built-ins", () => {
    expect(commandSource(command("dataviz", "Use this skill whenever..."))).toBe("harness");
  });

  /// Descriptions end in parentheses for ordinary reasons, so only the scope
  /// words count — otherwise `/clear` would file itself as a user command.
  it("is not fooled by a description that merely ends in parentheses", () => {
    expect(commandSource(command("clear", "Start a new session (resumable with /resume)"))).toBe(
      "harness",
    );
    expect(commandSource(command("fast", "Toggle fast mode (Opus 5)"))).toBe("harness");
  });
});

describe("groupCommands", () => {
  const commands = [
    command("compact", "Free up context"),
    command("model", "Set the AI model"),
    command("railway:deploy", "Deploy to Railway"),
    command("supalytics", "Query analytics. (user)"),
  ];

  it("orders recents, then harness, then everything installed", () => {
    expect(groupCommands(commands, ["supalytics"])).toEqual([
      { label: "Recently used", items: [commands[3]] },
      { label: null, items: [commands[0], commands[1]] },
      { label: null, items: [commands[2]] },
    ]);
  });

  /// A promoted command leaves its own group. Showing it twice would spend two
  /// of the seven visible rows saying the same thing.
  it("promotes rather than duplicates", () => {
    const names = groupCommands(commands, ["compact"]).flatMap((g) =>
      g.items.map((c) => c.name),
    );

    expect(names).toEqual(["compact", "model", "railway:deploy", "supalytics"]);
    expect(new Set(names).size).toBe(names.length);
  });

  it("ranks recents by the stored order, newest first", () => {
    const recent = groupCommands(commands, ["model", "compact"])[0];
    expect(recent.items.map((c) => c.name)).toEqual(["model", "compact"]);
  });

  /// The store outlives the commands it names — a skill gets uninstalled, a
  /// project-scoped command is left behind in another repo.
  it("drops remembered names that no longer exist", () => {
    const groups = groupCommands(commands, ["long-gone", "compact"]);
    expect(groups[0].items.map((c) => c.name)).toEqual(["compact"]);
  });

  it("caps recents so they cannot fill the window", () => {
    const many = ["a", "b", "c", "d", "e", "f"].map((n) => command(n));
    const groups = groupCommands(many, ["a", "b", "c", "d", "e", "f"]);
    expect(groups[0].items).toHaveLength(4);
  });

  it("drops empty groups rather than drawing an empty heading", () => {
    expect(groupCommands([command("compact", "Free up context")], [])).toEqual([
      { label: null, items: [command("compact", "Free up context")] },
    ]);
  });
});

describe("filterCommands prefixOnly", () => {
  const commands = [
    command("signin-flow", "Walk the login page"),
    command("railway:login", "Log in to Railway"),
    command("log", "Show the log"),
  ];

  /// Mid-text `/login` is as likely a route: only a name starting with what was
  /// typed may take Enter from the send.
  it("keeps name prefixes and drops description and substring matches", () => {
    expect(filterCommands(commands, "login").map((c) => c.name)).toEqual([
      "railway:login",
      "signin-flow",
    ]);
    expect(filterCommands(commands, "login", true).map((c) => c.name)).toEqual(["railway:login"]);
    expect(filterCommands(commands, "api", true)).toEqual([]);
  });
});

describe("usedInline", () => {
  const commands = [command("kiwi"), command("caveman")];

  it("finds the offered commands used past the start, and nothing else", () => {
    expect(usedInline("check /kiwi then\n/caveman and /usr/bin", commands)).toEqual([
      "kiwi",
      "caveman",
    ]);
    expect(usedInline("/kiwi at the start", commands)).toEqual([]);
    expect(usedInline("see https://x.com/kiwi", commands)).toEqual([]);
  });
});

describe("applyCommand", () => {
  const apply = (text: string, caret: number, name: string) =>
    applyCommand(text, slashSpan(text, caret)!, name);

  it("completes a half-typed name and leaves the caret past a space", () => {
    expect(apply("/comp", 5, "compact")).toEqual({ text: "/compact ", caret: 9 });
  });

  /// Picking a different command from inside a line that already has arguments
  /// must not eat them.
  it("keeps arguments already typed", () => {
    expect(apply("/rev the diff", 4, "review")).toEqual({
      text: "/review the diff",
      caret: 8,
    });
  });

  it("completes a bare slash", () => {
    expect(apply("/", 1, "usage")).toEqual({ text: "/usage ", caret: 7 });
  });

  /// A pick mid-sentence replaces its own token and nothing on either side.
  it("lands a pick mid-sentence and keeps the text around it", () => {
    expect(apply("check this with /ki then ship", 19, "kiwi")).toEqual({
      text: "check this with /kiwi then ship",
      caret: 22,
    });
    expect(apply("check this with /", 17, "kiwi")).toEqual({
      text: "check this with /kiwi ",
      caret: 22,
    });
    expect(apply("one\n/ki", 7, "kiwi")).toEqual({ text: "one\n/kiwi ", caret: 10 });
  });
});

describe("parseSlashCommand", () => {
  it("splits a command from its arguments", () => {
    expect(parseSlashCommand("/compact keep the diff notes")).toEqual({
      name: "compact",
      args: "keep the diff notes",
    });
  });

  it("reads a bare command", () => {
    expect(parseSlashCommand("/usage")).toEqual({ name: "usage", args: "" });
    expect(parseSlashCommand("/usage  ")).toEqual({ name: "usage", args: "" });
  });

  it("keeps namespaced names whole", () => {
    expect(parseSlashCommand("/railway:deploy now")).toEqual({
      name: "railway:deploy",
      args: "now",
    });
  });

  /// Multi-line arguments are ordinary — a command taking a pasted block still
  /// leads with its name.
  it("reads arguments spanning lines", () => {
    expect(parseSlashCommand("/spec build\na login page")).toEqual({
      name: "spec",
      args: "build\na login page",
    });
  });

  it("leaves prose alone", () => {
    expect(parseSlashCommand("check src/lib/slash.ts")).toBeNull();
    expect(parseSlashCommand("/")).toBeNull();
    expect(parseSlashCommand("// a comment")).toBeNull();
    expect(parseSlashCommand("/ spaced")).toBeNull();
  });
});
