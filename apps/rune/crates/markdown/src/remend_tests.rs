use super::remend;

/// Inputs and the answers the npm package gives for them.
#[rustfmt::skip]
const ANSWERS: &[(&str, &str)] = &[
    // Trailing space and backslash.
    ("", ""),
    ("plain text", "plain text"),
    ("one space ", "one space"),
    ("line break  ", "line break  "),
    ("ends in \\", "ends in \\"),
    ("**bold \\", "**bold \\\\**"),
    ("\\\\", "\\\\"),
    // Single tildes.
    ("20~25°C", "20\\~25°C"),
    ("漢~字", "漢\\~字"),
    ("~~a~b", "~~a\\~b~~"),
    ("`a~b", "`a~b`"),
    ("https://a.com/~me/x~y 1~2", "https://a.com/~me/x~y 1\\~2"),
    ("<a href='x~y'>1~2</a>", "<a href='x~y'>1\\~2</a>"),
    ("a~http://x~y", "a\\~http://x\\~y"),
    // Comparisons in lists.
    ("- > 25", "- \\> 25"),
    ("1. >= $10", "1. \\>= $10"),
    ("\n\n* >\n5", "\n\n* \\>\n5"),
    ("- > quote", "- > quote"),
    ("```\n- > 5", "```\n- > 5"),
    // Open tags.
    ("text <div class='a", "text"),
    ("a < b", "a < b"),
    ("`<b` <i", "`<b`"),
    ("$$ a <b", "$$ a <b$$"),
    ("a <b>c</b", "a <b>c"),
    // Setext underlines.
    ("Title\n-", "Title\n-\u{200B}"),
    ("Title\n--", "Title\n--\u{200B}"),
    ("Title\n=", "Title\n=\u{200B}"),
    ("Title\n---", "Title\n---"),
    ("Title\n- ", "Title\n-\u{200B}"),
    ("- item\n-", "- item\n-"),
    ("- item\n  -", "- item\n  -\u{200B}"),
    ("text\n2. x\n-", "text\n2. x\n-\u{200B}"),
    // Links and images.
    ("[label", "[label](streamdown:incomplete-link)"),
    ("[label](http://a.b", "[label](streamdown:incomplete-link)"),
    ("![alt", "![alt](streamdown:incomplete-image)"),
    ("![alt](x", "![alt](streamdown:incomplete-image)"),
    ("[a [b] c", "[a [b] c](streamdown:incomplete-link)"),
    ("[done](x) and [open", "[done](x) and [open](streamdown:incomplete-link)"),
    ("[done](x) [later] [", "[done](x) [later] [](streamdown:incomplete-link)"),
    ("[x `co", "[x `co](streamdown:incomplete-link)"),
    ("[**bold", "[**bold](streamdown:incomplete-link)"),
    ("[a](b [c](https://example.com/a/longer/address", "[a](b [c](streamdown:incomplete-link)"),
    ("[a](日本語日本語日本語", "[a](streamdown:incomplete-link)"),
    ("`[a", "`[a`"),
    ("```\n[a", "```\n[a"),
    // Emphasis.
    ("**bold", "**bold**"),
    ("*it", "*it*"),
    ("__under", "__under__"),
    ("_it", "_it_"),
    ("***both", "***both***"),
    ("~~gone", "~~gone~~"),
    ("**bold*", "**bold**"),
    ("~~gone~", "~~gone~~"),
    ("**a *b", "**a *b***"),
    ("*a **b", "*a **b***"),
    ("**a ~~b _c", "**a ~~b _c_~~**"),
    ("**bold**", "**bold**"),
    ("**a**b*", "**a**b*"),
    ("2 * 3", "2 * 3"),
    ("2*3", "2*3"),
    ("snake_case", "snake_case"),
    ("*a, *b", "*a, *b"),
    ("**漢字：**内", "**漢字：**内"),
    ("👍**x", "👍**x**"),
    ("(*a* **b", "(*a* **b**"),
    ("**a\n\nb", "**a\n\nb"),
    ("- **a\n- b", "- **a\n- b"),
    ("- **a\n- *b  ", "- **a\n- *b*  "),
    ("| **a", "| **a**"),
    ("# *a", "# *a*"),
    ("[**a](x) **b", "[**a](x) **b**"),
    ("$$a*b$$ *c", "$$a*b$$ *c*"),
    ("\\*a *b", "\\*a *b*"),
    ("**", "**"),
    ("****a", "****a****"),
    ("*a* *", "*a* *"),
    ("*a\nb *c", "*a\nb *c"),
    // Code spans.
    ("`code", "`code`"),
    ("``a `", "``a ``"),
    ("``a``", "``a``"),
    ("**a `b", "**a `b`**"),
    ("`a\n\nb", "`a\n\nb"),
    ("``` a\n``", "``` a\n``"),
    ("\\`a", "\\`a"),
    ("`", "`"),
    ("~~~\n`a", "~~~\n`a"),
    // Block math.
    ("$$x", "$$x$$"),
    ("$$x$", "$$x$$"),
    ("$$x\ny", "$$x\ny\n$$"),
    ("$$x\ny\n", "$$x\ny\n$$"),
    ("`$$` $$", "`$$` $$$$"),
    ("$5", "$5"),
];

#[test]
fn answers_as_the_original_does() {
    for (input, wanted) in ANSWERS {
        assert_eq!(remend(input), *wanted, "for {input:?}");
    }
}

#[test]
fn handles_every_character_boundary() {
    let text = "é **漢 _字_ [👍](x👨‍👩‍👧 `e\u{301} $$ü\n- ~~ñ <b\u{FEFF}";
    for (end, _) in text.char_indices() {
        remend(&text[..end]);
    }
}
