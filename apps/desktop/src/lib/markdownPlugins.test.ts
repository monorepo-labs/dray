import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { Streamdown } from "streamdown";
import { describe, expect, it } from "vitest";

import {
  FILE_CODE_CLASS,
  FILE_LINK_CLASS,
  FILE_PATH_CLASS,
  IMAGE_ROW_CLASS,
  linkBareUrls,
  LOCAL_IMAGE_CLASS,
  localImagePath,
  REHYPE_PLUGINS,
  REHYPE_PLUGINS_WITH_FILE_LINKS,
  REHYPE_PLUGINS_WITH_FILE_PATHS,
  TABLE_CELL_CLASS,
  walk,
  wrapCells,
} from "./markdownPlugins";
import { findBareUrls } from "./highlight";
import { isRelativePath } from "./filePath";

type Hast = {
  type: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: Hast[];
};

// The list's last entry is harden, and it is the only one under test — raw and
// sanitize both want a real unified pipeline around them.
function runHarden(tree: Hast) {
  const entry = (REHYPE_PLUGINS as unknown[]).at(-1) as [
    (options: Record<string, unknown>) => (tree: Hast) => void,
    Record<string, unknown>,
  ];
  const [plugin, options] = entry;
  plugin(options)(tree);
  return tree;
}

function text(tree: Hast): string {
  if (tree.type === "text") return tree.value ?? "";
  return (tree.children ?? []).map(text).join("");
}

function link(href: string, children: Hast[]): Hast {
  return { type: "root", children: [{ type: "element", tagName: "a", properties: { href }, children }] };
}

describe("REHYPE_PLUGINS", () => {
  // Greptile wraps every severity badge in `<a href="#">`, so this shape lands
  // in the PR panel on more or less every review.
  it("unwraps a bare fragment link without annotating it", () => {
    const badge: Hast = {
      type: "element",
      tagName: "img",
      properties: { alt: "P1", src: "https://greptile-static-assets.s3.amazonaws.com/badges/p1.svg" },
      children: [],
    };
    const out = runHarden(link("#", [badge]));

    expect(text(out)).toBe("");
    expect(out.children?.[0]?.children?.[0]).toMatchObject({ tagName: "img" });
  });

  it("leaves a relative path as its own text", () => {
    const out = runHarden(link("src/lib/pr.ts", [{ type: "text", value: "src/lib/pr.ts" }]));

    expect(text(out)).toBe("src/lib/pr.ts");
    expect(out.children?.[0]?.tagName).toBe("span");
  });

  it("keeps a real link a link", () => {
    const out = runHarden(link("https://example.com/x", [{ type: "text", value: "x" }]));

    expect(out.children?.[0]).toMatchObject({
      tagName: "a",
      properties: { href: "https://example.com/x", target: "_blank" },
    });
  });
});

describe("rehypeFilePaths", () => {
  const paragraph = (children: Hast[]): Hast => ({
    type: "root",
    children: [{ type: "element", tagName: "p", properties: {}, children }],
  });

  /// Every element the walk marked, wherever it ended up in the tree.
  const marked = (node: Hast): Hast[] =>
    (node.children ?? []).flatMap((child) =>
      child.properties?.className ? [child] : marked(child),
    );

  it("splits a path out of a sentence and marks it", () => {
    const tree = paragraph([{ type: "text", value: "I changed /a/b/Footer.js today" }]);
    walk(tree);

    const parts = tree.children![0].children!;
    expect(parts.map((c) => c.value ?? c.children![0].value)).toEqual([
      "I changed ",
      "/a/b/Footer.js",
      " today",
    ]);
    expect(marked(tree)[0].properties).toEqual({
      className: [FILE_PATH_CLASS],
      title: "/a/b/Footer.js",
    });
  });

  /// Punctuation stays outside the run, so the path on `title` is the path and
  /// nothing else. Opening `/a/b.ts).` would fail in a way nobody could read.
  it("puts the path and only the path inside the span", () => {
    const tree = paragraph([{ type: "text", value: "see (/a/b.ts)." }]);
    walk(tree);

    expect(marked(tree)[0].properties?.title).toBe("/a/b.ts");
    expect(marked(tree)[0].children).toEqual([{ type: "text", value: "/a/b.ts" }]);
  });

  /// A locator stays in the label and off the path, and rides `data-line` so
  /// the click can land on it. Left out of the label it dangled beside the
  /// link as plain text and read as half-converted; left on the path it named
  /// a file that does not exist.
  it("keeps a locator in the label and on data-line, off the path", () => {
    const tree = paragraph([{ type: "text", value: "see /a/b.ts:12 there" }]);
    walk(tree);

    const [span] = marked(tree);
    expect(span.properties).toMatchObject({ title: "/a/b.ts", dataLine: "12" });
    expect(span.children).toEqual([{ type: "text", value: "/a/b.ts:12" }]);
    expect(tree.children?.[0].children?.at(-1)).toEqual({ type: "text", value: " there" });
  });

  /// Bots name their proof as a mention, and a mention of a picture or video
  /// is the one bare name that reads as a file. `@me` and `@foo.ts` stay prose.
  it("marks an @ mention of a picture or video, keeping the @ in the label", () => {
    const tree = paragraph([
      { type: "text", value: "Proof: @shot.png, @/home/u/out/demo.mp4 and @out/b.webm. Ping @me about @foo.ts" },
    ]);
    walk(tree);

    expect(marked(tree).map((s) => [s.properties?.title, s.children?.[0].value])).toEqual([
      ["shot.png", "@shot.png"],
      ["/home/u/out/demo.mp4", "@/home/u/out/demo.mp4"],
      ["out/b.webm", "@out/b.webm"],
    ]);
  });

  /// A relative path is marked as written — the pass has no cwd — and prose
  /// that only shares its shape is not. The bubble's own rule, so the two
  /// surfaces link the same words.
  it("marks a relative path as written and leaves prose alone", () => {
    const tree = paragraph([{ type: "text", value: "edit src/lib/a.ts:12 and/or 24/7" }]);
    walk(tree);

    const [span] = marked(tree);
    expect(marked(tree)).toHaveLength(1);
    expect(span.properties).toMatchObject({ title: "src/lib/a.ts", dataLine: "12" });
    expect(span.children).toEqual([{ type: "text", value: "src/lib/a.ts:12" }]);
  });

  it("converts a markdown link whose href is a relative path", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "src/a.ts" },
        children: [{ type: "text", value: "a.ts" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)[0].properties?.title).toBe("src/a.ts");
  });

  /// The shape an agent writes most readily. Left as an anchor it raised the
  /// external-link confirmation for something that is not a URL, and then had
  /// nowhere to go.
  it("converts a markdown link whose href is a path, keeping its label", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "/Users/me/app/Footer.js" },
        children: [{ type: "text", value: "Footer.js" }],
      },
    ]);
    walk(tree);

    const [span] = marked(tree);
    expect(span.tagName).toBe("span");
    expect(span.properties?.title).toBe("/Users/me/app/Footer.js");
    expect(span.children).toEqual([{ type: "text", value: "Footer.js" }]);
    // Drawn as the link its author wrote, not as a path found in a sentence.
    expect(span.properties?.className).toEqual([FILE_PATH_CLASS, FILE_LINK_CLASS]);
  });

  /// The one way to write a path holding a space as a markdown link, since a
  /// bare space there ends the href.
  it("decodes an escaped href before judging it", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "/Users/me/My%20Project/x.ts" },
        children: [{ type: "text", value: "x.ts" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)[0].properties?.title).toBe("/Users/me/My Project/x.ts");
  });

  /// A malformed escape throws, and a link nobody can decode is still a link.
  it("survives an href that will not decode", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "/Users/me/100%/x.ts" },
        children: [{ type: "text", value: "x.ts" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)[0].properties?.title).toBe("/Users/me/100%/x.ts");
  });

  it("leaves a markdown link to a real URL as a link", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "https://example.com/a/b" },
        children: [{ type: "text", value: "the docs" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)).toEqual([]);
    expect(tree.children![0].children![0].tagName).toBe("a");
  });

  /// That text already belongs to a link. A second one nested inside it would
  /// fire both on one click.
  it("leaves a path alone inside a real link's label", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "https://example.com" },
        children: [{ type: "text", value: "see /a/b.ts" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)).toEqual([]);
  });

  /// Splitting a highlighted block's text would break its tokens, and the path
  /// is already drawn there.
  it("leaves a fenced block alone", () => {
    const tree = paragraph([]);
    tree.children!.push({
      type: "element",
      tagName: "pre",
      properties: {},
      children: [
        {
          type: "element",
          tagName: "code",
          properties: {},
          children: [{ type: "text", value: "open /a/b.ts" }],
        },
      ],
    });
    walk(tree);

    expect(marked(tree)).toEqual([]);
  });

  it("leaves an autolinked URL alone", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "a",
        properties: { href: "https://example.com/a/b" },
        children: [{ type: "text", value: "https://example.com/a/b" }],
      },
    ]);
    walk(tree);

    expect(marked(tree)).toEqual([]);
  });

  /// Inline code is copied as a command, so a path in it drawn as `@fx` was
  /// copied as `@fx` and the command failed (#1487).
  it("leaves a path inside inline code as written", () => {
    const command = "! boat ssh bx_r2n3rxr7 -t /home/user/.local/bin/fx login grok";
    const tree = paragraph([
      {
        type: "element",
        tagName: "code",
        properties: {},
        children: [{ type: "text", value: command }],
      },
    ]);
    walk(tree);

    expect(marked(tree)).toEqual([]);
    expect(tree.children![0].children![0].children).toEqual([{ type: "text", value: command }]);
  });

  /// A lone path in code still opens, but its text stays as written.
  it("marks inline code that is one path and nothing else", () => {
    const tree = paragraph([
      {
        type: "element",
        tagName: "code",
        properties: {},
        children: [{ type: "text", value: "src/a.ts:12" }],
      },
    ]);
    walk(tree);

    const [span] = marked(tree);
    expect(span.properties).toMatchObject({
      className: [FILE_PATH_CLASS, FILE_CODE_CLASS],
      title: "src/a.ts",
      dataLine: "12",
    });
    expect(span.children).toEqual([{ type: "text", value: "src/a.ts:12" }]);
  });

  /// Through Streamdown, since what reaches the walk as inline code is its call.
  it("marks a path in prose and leaves one in code as written", () => {
    const html = renderToStaticMarkup(
      createElement(
        Streamdown,
        { mode: "static", rehypePlugins: REHYPE_PLUGINS_WITH_FILE_PATHS },
        "See /a/b.ts and `/a/d.ts`, then run `fx -t /home/user/.local/bin/fx login`.\n\n```sh\ncat /a/c.ts\n```",
      ),
    );
    const titles = [...html.matchAll(new RegExp(`class="${FILE_PATH_CLASS}" title="([^"]*)"`, "g"))];
    expect(titles.map((m) => m[1])).toEqual(["/a/b.ts"]);
    expect(html).toContain("fx -t /home/user/.local/bin/fx login</code>");
    expect(html).toContain(`class="${FILE_PATH_CLASS} ${FILE_CODE_CLASS}" title="/a/d.ts">/a/d.ts</span>`);
  });

  it("leaves a tree with no path in it untouched", () => {
    const tree = paragraph([{ type: "text", value: "nothing here" }]);
    const before = tree.children![0].children;
    walk(tree);

    expect(tree.children![0].children).toBe(before);
  });
});

describe("rehypeTableCells", () => {
  function cell(tagName: "th" | "td", value: string): Hast {
    return { type: "element", tagName, properties: {}, children: [{ type: "text", value }] };
  }

  it("wraps each cell's content in one block carrying the width hook", () => {
    const row: Hast = {
      type: "element",
      tagName: "tr",
      properties: {},
      children: [cell("th", "Theme"), cell("td", "Rosé Pine")],
    };
    const tree: Hast = {
      type: "root",
      children: [{ type: "element", tagName: "table", properties: {}, children: [row] }],
    };
    wrapCells(tree);

    for (const c of row.children!) {
      expect(c.children).toHaveLength(1);
      expect(c.children![0]).toMatchObject({
        tagName: "div",
        properties: { className: [TABLE_CELL_CLASS] },
      });
    }
    expect(text(row.children![1])).toBe("Rosé Pine");
  });

  it("touches nothing outside a cell", () => {
    const prose: Hast = {
      type: "element",
      tagName: "p",
      properties: {},
      children: [{ type: "text", value: "no table here" }],
    };
    const tree: Hast = { type: "root", children: [prose] };
    wrapCells(tree);

    expect(prose.children).toEqual([{ type: "text", value: "no table here" }]);
  });
});


describe("anchorToFile locators", () => {
  const convert = (href: string) => {
    const tree = {
      type: "root",
      children: [
        {
          type: "element",
          tagName: "p",
          children: [
            {
              type: "element",
              tagName: "a",
              properties: { href },
              children: [{ type: "text", value: "x" }],
            },
          ],
        },
      ],
    };
    walk(tree);
    const span = tree.children[0].children[0];
    return span.tagName === "span" ? span.properties : null;
  };

  /// Asking whether the whole href is a path skips the locator split, so this
  /// linked to a file literally named `b.ts:12`.
  it("splits a locator off an absolute href", () => {
    expect(convert("/a/b.ts:12")).toMatchObject({ title: "/a/b.ts", dataLine: "12" });
  });

  /// The relative rule wants a filename at the end, and `a.ts:12` is not one,
  /// so this was refused outright rather than converted.
  it("splits a locator off a relative href", () => {
    expect(convert("src/a.ts:12")).toMatchObject({ title: "src/a.ts", dataLine: "12" });
    expect(convert("src/a.ts:L12")).toMatchObject({ title: "src/a.ts", dataLine: "12" });
  });

  it("still converts an href with no locator", () => {
    expect(convert("/a/b.ts")).toMatchObject({ title: "/a/b.ts" });
    expect(convert("src/a.ts")).toMatchObject({ title: "src/a.ts" });
  });

  /// A partial match would mean the author wrote something merely containing a
  /// path, and linking the recognised part names a file nobody typed.
  it("refuses an href the match does not span whole", () => {
    expect(convert("see src/a.ts here")).toBeNull();
    expect(convert("https://example.com/a/b")).toBeNull();
    expect(convert("#anchor")).toBeNull();
  });
});

describe("scoped package imports", () => {
  /// The shape agent prose carries most that this rule would otherwise resolve
  /// against the reader's own checkout.
  it("are not checkout paths", () => {
    expect(isRelativePath("@scope/pkg/index.js")).toBe(false);
    expect(isRelativePath("@anthropic-ai/sdk/index.js")).toBe(false);
  });

  it("does not disturb an ordinary relative path", () => {
    expect(isRelativePath("apps/desktop/src/lib/highlight.ts")).toBe(true);
    expect(isRelativePath(".github/workflows/ci.yml")).toBe(true);
  });
});

describe("findBareUrls", () => {
  const hrefs = (text: string) => findBareUrls(text).map((u) => u.href);

  it("links a bare host, with its path, minus the sentence's punctuation", () => {
    expect(hrefs("See drayhq.com/docs, then docs.github.com.")).toEqual([
      "https://drayhq.com/docs",
      "https://docs.github.com",
    ]);
    expect(hrefs("(example.co.uk)")).toEqual(["https://example.co.uk"]);
    expect(hrefs("example.com?q=1 example.com#top localhost:3000?x=1")).toEqual([
      "https://example.com?q=1",
      "https://example.com#top",
      "http://localhost:3000?x=1",
    ]);
  });

  it("links a local address only with a port, over http", () => {
    expect(hrefs("open localhost:3000/app or 127.0.0.1:8080")).toEqual([
      "http://localhost:3000/app",
      "http://127.0.0.1:8080",
    ]);
    expect(hrefs("runs on localhost")).toEqual([]);
    expect(hrefs("on the LAN at 192.168.1.20:5173")).toEqual(["http://192.168.1.20:5173"]);
  });

  it("opens a host that merely starts with a digit over https", () => {
    expect(hrefs("see 1password.com and 37signals.com/shape-up")).toEqual([
      "https://1password.com",
      "https://37signals.com/shape-up",
    ]);
  });

  it("leaves file names, paths, emails and versions alone", () => {
    expect(
      hrefs(
        "README.md main.rs app.py Dray.app libx.so Node.js Makefile.in config.h.in src/foo.com me@example.com v1.2.3 e.g. example.community config.dev.ts",
      ),
    ).toEqual([]);
  });
});

describe("linkBareUrls", () => {
  it("wraps prose but not code or an existing link", () => {
    const tree: Hast = {
      type: "root",
      children: [
        { type: "text", value: "go to drayhq.com now" },
        { type: "element", tagName: "code", children: [{ type: "text", value: "drayhq.com" }] },
        {
          type: "element",
          tagName: "a",
          properties: { href: "https://x.com" },
          children: [{ type: "text", value: "x.com" }],
        },
      ],
    };
    linkBareUrls(tree);
    expect(tree.children?.map((c) => c.tagName ?? c.value)).toEqual([
      "go to ",
      "a",
      " now",
      "code",
      "a",
    ]);
    expect(tree.children?.[1].properties?.href).toBe("https://drayhq.com");
    expect(tree.children?.[3].children?.[0].value).toBe("drayhq.com");
  });
});

describe("local images", () => {
  // The whole pipeline, since the bug lived in the order: sanitize drops a
  // `file://` source and harden rewrites or blocks every other local one.
  function render(md: string): string {
    return renderToStaticMarkup(
      createElement(Streamdown, { mode: "static", rehypePlugins: REHYPE_PLUGINS_WITH_FILE_PATHS }, md),
    );
  }

  function marked(html: string): string[] {
    const re = new RegExp(`class="${LOCAL_IMAGE_CLASS}" title="([^"]*)"`, "g");
    return [...html.matchAll(re)].map((m) => m[1]);
  }

  it("marks every shape of local source an agent writes", () => {
    const html = render(
      [
        "![hero](/Users/me/.dray/browser/recordings/abc/hero.png)",
        "![a](docs/shot.png) ![b](./shot.png) ![c](file:///Users/me/a%20b.png)",
        "![d](</Users/me/My Shots/a.png>)",
      ].join("\n\n"),
    );
    expect(marked(html)).toEqual([
      "/Users/me/.dray/browser/recordings/abc/hero.png",
      "docs/shot.png",
      "./shot.png",
      "/Users/me/a b.png",
      "/Users/me/My Shots/a.png",
    ]);
    expect(html).toContain('data-alt="hero"');
  });

  it("leaves a web image to Streamdown", () => {
    const html = render("![web](https://example.com/a.png)");
    expect(marked(html)).toEqual([]);
    expect(html).toContain('src="https://example.com/a.png"');
  });

  it("loads relative images in a markdown file, and links only what was written", () => {
    const html = renderToStaticMarkup(
      createElement(
        Streamdown,
        { mode: "static", rehypePlugins: REHYPE_PLUGINS_WITH_FILE_LINKS },
        [
          "![shot](images/a.png) See [the plan](docs/PLAN.md#top), src/lib/foo.ts and [site](https://example.com).",
          "[a](guide.md) [b](../README.md) [c](docs/) [d](/abs/x.ts#L4) [e](#heading) [f](mailto:a@b.c)",
        ].join("\n\n"),
      ),
    );
    expect(marked(html)).toEqual(["images/a.png"]);
    const links = [...html.matchAll(/class="([^"]*)" title="([^"]*)"/g)].filter((m) =>
      m[1].includes(FILE_PATH_CLASS),
    );
    expect(links.map((m) => m[2])).toEqual([
      "./docs/PLAN.md",
      "./guide.md",
      "../README.md",
      "./docs/",
      "/abs/x.ts",
    ]);
    expect(html).toContain('data-line="4"');
    expect(links[0][1]).toContain(FILE_LINK_CLASS);
    expect(html).toContain("src/lib/foo.ts and");
    expect(html).toContain('data-streamdown="link"');
  });

  it("reads which sources name a file", () => {
    expect(localImagePath("/a/b.png")).toBe("/a/b.png");
    expect(localImagePath("/a/My%20b.png")).toBe("/a/My b.png");
    expect(localImagePath("shot.png")).toBe("shot.png");
    for (const src of [
      "https://x.com/a.png",
      "data:image/png;base64,AA",
      "//cdn/a.png",
      "~/a.png",
      "$HOME/a.png",
      "#x",
      "",
    ]) {
      expect(localImagePath(src)).toBeNull();
    }
  });
});

describe("image rows", () => {
  function render(md: string): string {
    return renderToStaticMarkup(
      createElement(Streamdown, { mode: "static", rehypePlugins: REHYPE_PLUGINS_WITH_FILE_PATHS }, md),
    );
  }

  /// Each row's pictures, as the sources and local paths it holds.
  function rows(html: string): string[][] {
    const parts = html.split(`class="${IMAGE_ROW_CLASS}"`).slice(1);
    return parts.map((part) => {
      const inner = part.split("<p")[0];
      return [...inner.matchAll(/(?:src|title)="([^"]*)"/g)].map((m) => m[1]);
    });
  }

  it("gathers image-only paragraphs into one row, web and local alike", () => {
    const html = render(
      [
        "Screens:",
        "![a](https://img.drayhq.com/a.png)\n![b](https://img.drayhq.com/b.png)",
        "![c](/tmp/c.png)",
        "![d](https://img.drayhq.com/d.png)",
        "And the desktop one:",
        "![e](https://img.drayhq.com/e.png)",
      ].join("\n\n"),
    );
    expect(rows(html)).toEqual([
      ["https://img.drayhq.com/a.png", "https://img.drayhq.com/b.png", "/tmp/c.png", "https://img.drayhq.com/d.png"],
      ["https://img.drayhq.com/e.png"],
    ]);
  });

  it("leaves an image in a sentence or a link where it is", () => {
    const html = render(
      "See ![x](https://img.drayhq.com/x.png) here.\n\n[![badge](https://img.shields.io/b.svg)](https://example.com)",
    );
    expect(html).not.toContain(IMAGE_ROW_CLASS);
  });
});
