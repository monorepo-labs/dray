import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { inlineMark } from "@/components/chat/InlineMark";
import { highlightSegments } from "@/lib/highlight";

/// A sent message as its bubble draws it, classes and link attributes dropped.
const drawn = (text: string) =>
  renderToStaticMarkup(<>{highlightSegments(text).map((s, i) => inlineMark(s, i) ?? s.text)}</>).replace(
    /<(\w+) [^>]*>/g,
    "<$1>",
  );

describe("marks inside marks", () => {
  it.each([
    ["***both***", "<em><strong>both</strong></em>"],
    ["___both___", "<em><strong>both</strong></em>"],
    ["say ***both*** now", "say <em><strong>both</strong></em> now"],
    ["***both*, bold**", "<strong><em>both</em>, bold</strong>"],
    ["***both**, italic*", "<em><strong>both</strong>, italic</em>"],
    ["**bold *both***", "<strong>bold <em>both</em></strong>"],
    ["*italic **both***", "<em>italic <strong>both</strong></em>"],
    ["**a *b* c**", "<strong>a <em>b</em> c</strong>"],
    ["*a **b** c*", "<em>a <strong>b</strong> c</em>"],
    ["**_both_** and _**both**_", "<strong><em>both</em></strong> and <em><strong>both</strong></em>"],
    ["~~**gone**~~ and **~~gone~~**", "<s><strong>gone</strong></s> and <strong><s>gone</s></strong>"],
    ["~~***all***~~", "<s><em><strong>all</strong></em></s>"],
    ["**a ~~b **c** d~~ e**", "<strong>a <s>b <strong>c</strong> d</s> e</strong>"],
    ["**a **b** c**", "<strong>a <strong>b</strong> c</strong>"],
    ["*a *b* c*", "<em>a <em>b</em> c</em>"],
    ["*a *b**", "<em>a <em>b</em></em>"],
    ["_a _b__, c", "<em>a <em>b</em></em>, c"],
    ["*a *b (**!c**) d* e*", "<em>a <em>b (<strong>!c</strong>) d</em> e</em>"],
    ["**a (**!b**) c**", "<strong>a (<strong>!b</strong>) c</strong>"],
    ["**use (**--force**) or \"**-f**\" now**", "<strong>use (<strong>--force</strong>) or &quot;<strong>-f</strong>&quot; now</strong>"],
    ["**a ~~**--b**~~ c**", "<strong>a <s><strong>--b</strong></s> c</strong>"],
    ["*a (*b*) \"**c**\", d*", "<em>a (<em>b</em>) &quot;<strong>c</strong>&quot;, d</em>"],
    ["~~**_all_**~~.", "<s><strong><em>all</em></strong></s>."],
    ["**note:**text", "<strong>note:</strong>text"],
    ["*args and *x*", "*args and <em>x</em>"],
    ["*a ~~b* c~~", "<em>a ~~b</em> c~~"],
    ["~~**!a**~~", "<s><strong>!a</strong></s>"],
    ["**`code` in bold**", "<strong><code>code</code> in bold</strong>"],
    ["[**bold** label](https://a.com)", "<a><strong>bold</strong> label</a>"],
    ["**see [docs](https://a.com)**", "<strong>see <a>docs</a></strong>"],
    ["*a [**b `c`**](https://a.com)*", "<em>a <a><strong>b <code>c</code></strong></a></em>"],
  ])("draws %s", (text, html) => {
    expect(drawn(text)).toBe(html);
  });

  it.each([
    ["**Use *args here**", "<strong>Use *args here</strong>"],
    ["**2*3**", "<strong>2*3</strong>"],
    ["*a**b*", "<em>a**b</em>"],
    ["*a *b**c* d*", "<em>a <em>b**c</em> d</em>"],
    ["Press **[**.", "Press <strong>[</strong>."],
    ["**use [**, *then (\"*.", "<strong>use [</strong>, <em>then (&quot;</em>."],
    ["*a **b*", "<em>a **b</em>"],
    ["***args** x", "*<strong>args</strong> x"],
    ["**!important** and **...**", "<strong>!important</strong> and <strong>...</strong>"],
    ['say (**"a"**, *b*).', "say (<strong>&quot;a&quot;</strong>, <em>b</em>)."],
  ])("keeps a lone symbol in %s as text", (text, html) => {
    expect(drawn(text)).toBe(html);
  });

  /// Code is literal, and a link's address is no text to close a mark in.
  it.each([
    ["`**raw**`", "<code>**raw**</code>"],
    ["*the `*args` option*", "<em>the <code>*args</code> option</em>"],
    ["_see [docs](https://a.com/a_b_)_", "<em>see <a>docs</a></em>"],
    ["_use snake_case here_", "<em>use snake_case here</em>"],
    ["**see https://a.com/(_x_)**", "<strong>see https://a.com/(_x_)</strong>"],
  ])("keeps what is no mark in %s", (text, html) => {
    expect(drawn(text)).toBe(html);
  });

  it.each(["***", "***half", "**half *open", "**bold***", "*args, **kwargs", "Use *args, **kwargs", "2 ** 3 ** 4"])(
    "drops no character of %s",
    (text) => {
      expect(highlightSegments(text).map((s) => s.text).join("")).toBe(text);
      const plain = drawn(text).replace(/<[^>]+>/g, "");
      if (!text.startsWith("**bold")) expect(plain).toBe(text);
      else expect(plain).toBe("bold*");
    },
  );

  it("stays linear on runs that close nothing", () => {
    const started = performance.now();
    for (const run of ["*a b*** ", "***a** ", "**a *b ", "*a `b ", "_a [b "]) highlightSegments(run.repeat(8_000));
    expect(performance.now() - started).toBeLessThan(2_000);
  });
});
