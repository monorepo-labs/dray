//! What colour each piece of code is: `rune-highlights` finds the tokens, and
//! the rules in `colours.txt` say what Shiki would have painted them
//! (`scripts/colours.mjs` learns them, for every theme in one table).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use rune::{Color, Span};
use rune_highlights::{Highlighter, Lang, Token};

/// A file of more lines is left plain (`tokenizeMaxLength`, which counts lines).
pub(crate) const MAX_LINES: usize = 100_000;
/// A line this long is left plain, and a longer one is cut
/// (`tokenizeMaxLineLength`), counted as JavaScript counts.
pub(crate) const MAX_LINE: usize = 1000;
/// A rule beats a plainer one by more than this.
const MARGIN: u16 = 4;

const INKS: usize = 23;

static TABLE: LazyLock<Table> = LazyLock::new(|| Table::read(include_str!("colours.txt")));
static KINDS: LazyLock<HashMap<&'static str, Vec<Option<Color>>>> = LazyLock::new(|| {
    let row = |line: &'static str| {
        let mut cells = line.split(' ');
        Some((cells.next()?, cells.map(hex).collect()))
    };
    include_str!("kinds.txt").lines().filter_map(row).collect()
});
static LANGUAGES: LazyLock<Languages> = LazyLock::new(|| Languages::read(include_str!("languages.txt")));

/// One Shiki theme's own colours, for what stands round the code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Chrome {
    pub bg: Color,
    pub fg: Color,
    pub added: Option<Color>,
    pub deleted: Option<Color>,
}

/// A Shiki theme, as its place in the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ThemeAt(u8);

impl ThemeAt {
    /// The theme Shiki calls `name`.
    pub fn named(name: &str) -> Option<ThemeAt> {
        let at = TABLE.themes.iter().position(|(theme, _)| *theme == name)?;
        Some(ThemeAt(at as u8))
    }

    /// Its colours round the code.
    pub fn chrome(self) -> Chrome {
        TABLE.themes[self.0 as usize].1
    }

    /// Its place in the table.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// One of Rune's own kinds of token, or `None` for the theme's text.
    pub fn kind(self, name: &str) -> Option<Color> {
        *KINDS.get(name)?.get(self.index())?
    }

    /// `run` painted as `ink` is here.
    pub fn paint(self, run: Range<usize>, ink: Ink) -> Span {
        let Pigment { colour, style } = self.pigment(ink);
        let colour = colour.unwrap_or(self.chrome().fg);
        Span {
            color: Some(colour),
            italic: style & ITALIC != 0,
            weight: (style & BOLD != 0).then_some(700.0),
            underline: (style & UNDERLINE != 0).then_some(colour),
            ..Span::new(run.start, run.end)
        }
    }

    fn pigment(self, ink: Ink) -> Pigment {
        let at = TABLE.palettes[ink.0 as usize][self.0 as usize];
        at.checked_sub(1)
            .map_or(Pigment::default(), |at| TABLE.pigments[at as usize])
    }
}

/// How one theme draws an ink. No colour is the theme's own text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pigment {
    colour: Option<Color>,
    style: u8,
}

/// TextMate's font styles, as Shiki numbers them.
const ITALIC: u8 = 1;
const BOLD: u8 = 2;
const UNDERLINE: u8 = 4;

/// A colour in every theme at once, so a theme change repaints without reading the code again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Ink(u16);

/// The coloured parts of a text, in order. What they leave out is plain.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Paint(Vec<(Range<u32>, Ink)>);

impl Paint {
    /// Colours a file's text, its longest lines left plain.
    pub fn of_file(lang: Option<Lang>, code: &str) -> Paint {
        let mut paint = Paint::new(lang, code);
        paint.skip_long_lines(code);
        paint
    }

    /// Colours `code`, or nothing where the language is not one we know.
    pub fn new(lang: Option<Lang>, code: &str) -> Paint {
        let Some(lang) = lang else { return Paint::default() };
        thread_local!(static HIGHLIGHTER: std::cell::RefCell<Highlighter> = Highlighter::new().into());
        let tokens = HIGHLIGHTER.with_borrow_mut(|h| h.highlight(lang, code));
        let list = pieces(code, &tokens);
        let matter = front_matter(lang, code);
        let mut inks: Vec<Option<Ink>> = (0..list.len())
            .map(|i| {
                let yaml = matter.contains(&(list[i].start as usize));
                TABLE.pick(if yaml { "yaml" } else { lang.name() }, &list, i)
            })
            .collect();
        if matches!(lang.name(), "typescript" | "tsx" | "javascript" | "jsx") {
            settle(code, &list, &mut inks);
        }
        let mut out: Vec<(Range<u32>, Ink)> = Vec::with_capacity(list.len());
        for (piece, ink) in list.iter().zip(inks) {
            let Piece { start, end, .. } = *piece;
            let Some(ink) = ink else { continue };
            match out.last_mut() {
                Some((range, last)) if range.end == start && *last == ink => range.end = end,
                _ => out.push((start..end, ink)),
            }
        }
        Paint(out)
    }

    /// The coloured parts of `line`, counted from its start.
    pub fn on(&self, line: Range<usize>) -> impl Iterator<Item = (Range<usize>, Ink)> {
        let from = self.0.partition_point(|(range, _)| range.end as usize <= line.start);
        self.0[from..]
            .iter()
            .take_while(move |(range, _)| (range.start as usize) < line.end)
            .map(move |(range, ink)| {
                let start = (range.start as usize).max(line.start) - line.start;
                (start..(range.end as usize).min(line.end) - line.start, *ink)
            })
    }

    fn skip_long_lines(&mut self, code: &str) {
        let mut at = 0;
        for line in code.split_inclusive('\n') {
            let range = at..at + line.len();
            at = range.end;
            if line.len() < MAX_LINE || line.trim_end_matches(['\n', '\r']).encode_utf16().count() < MAX_LINE {
                continue;
            }
            self.0
                .retain(|(run, _)| run.end as usize <= range.start || run.start as usize >= range.end);
        }
    }
}

/// Paints the marks of JavaScript and TypeScript that no neighbour tells apart:
/// the `?` and `:` of a choice, and a `<` or `>`, which is a bracket where it has
/// a partner round types and an operator where it has none.
fn settle(code: &str, list: &[Piece], inks: &mut [Option<Ink>]) {
    let text = |i: usize| &code[list[i].start as usize..list[i].end as usize];
    let touch = |i: usize| i > 0 && i < list.len() && list[i - 1].end == list[i].start;
    let after = |i: usize| if touch(i + 1) { text(i + 1) } else { "" };
    let before = |i: usize| if touch(i) { text(i - 1) } else { "" };
    let starts_line = |i: usize| i > 0 && code[list[i - 1].end as usize..list[i].start as usize].contains('\n');
    let word = |s: &str| s.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$');
    let marks = |s: &str| matches!(s, "<" | ">" | "=");
    // The `?`s and `<`s with no partner yet, each with how deep in brackets it stands.
    let (mut asks, mut opens) = (Vec::<(i32, usize)>::new(), Vec::<(i32, usize)>::new());
    let mut depth = 0;
    for i in 0..list.len() {
        if TABLE.tokens[list[i].token.index()].prose {
            continue;
        }
        let operator = list[i].token.name().starts_with("operator");
        match text(i) {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                asks.retain(|(deep, _)| *deep <= depth);
                opens.retain(|(deep, _)| *deep <= depth);
            }
            ";" => {
                asks.retain(|(deep, _)| *deep < depth);
                opens.retain(|(deep, _)| *deep < depth);
            }
            // `a?: T` and `a?.b` touch what is before them, or start a line as
            // `?.b`, and `??` is two.
            "?" if !touch(i) && !matches!(after(i), "?" | ".") => asks.push((depth, i)),
            ":" if asks.last().is_some_and(|(deep, _)| *deep == depth) => {
                let ask = asks.pop().map_or(i, |(_, ask)| ask);
                // One Light alone paints it another way inside JSX, which the table can tell.
                if inks[ask] != TABLE.ask_in_jsx {
                    inks[ask] = TABLE.ask;
                }
                inks[i] = inks[ask];
            }
            ">" if before(i) == "=" => {}
            mark @ ("<" | ">") if operator => {
                if mark == "<" && before(i) != "<" && !matches!(after(i), "<" | "=") && (touch(i) || touch(i + 1)) {
                    opens.push((depth, i));
                } else if mark == ">"
                    && (touch(i) || starts_line(i))
                    && let Some((_, open)) = opens.pop_if(|(deep, _)| *deep == depth)
                {
                    // `f(a<b, c>d)` compares twice, where `(<A>b)` and `A<B>extends` do not.
                    let on = word(after(i)) && !matches!(after(i), "extends" | "implements");
                    if !(on && (word(before(open)) || matches!(before(open), ")" | "]"))) {
                        (inks[open], inks[i]) = (TABLE.angle, TABLE.angle);
                        continue;
                    }
                }
                // `<=` and the like are painted right already. None is longer than `>>>=`.
                let left = (0..i).rev().take(3).take_while(|j| touch(j + 1) && marks(text(*j)));
                let right = (i + 1..list.len()).take(3).take_while(|j| touch(*j) && marks(text(*j)));
                if left.chain(right).all(|j| text(j) == mark) {
                    let shifts = before(i) == mark || after(i) == mark;
                    inks[i] = if shifts { TABLE.shift } else { TABLE.compare };
                }
            }
            // `Array<-1>`.
            "-" if before(i) == "<" => {}
            // No type holds one of these, so what stands open before it compared.
            "+" | "-" | "*" | "/" | "%" | "!" | "^" | "~" if operator => opens.retain(|(deep, _)| *deep < depth),
            twice @ ("&" | "|" | "=") if operator && (before(i) == twice || after(i) == twice) => {
                opens.retain(|(deep, _)| *deep < depth);
            }
            _ => {}
        }
    }
}

/// The lines between the dashes a Markdown file may start with, which Shiki
/// paints as YAML. Markdown's own rules take a string for one in any fence.
fn front_matter(lang: Lang, code: &str) -> Range<usize> {
    let (first, rest) = code.split_once('\n').unwrap_or_default();
    if lang.name() != "markdown" || first.trim_end() != "---" {
        return 0..0;
    }
    let from = first.len() + 1;
    let mut at = from;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return from..at;
        }
        at += line.len();
    }
    0..0
}

struct Languages {
    tags: HashMap<&'static str, Lang>,
    files: HashMap<&'static str, Lang>,
}

impl Languages {
    fn read(text: &'static str) -> Languages {
        let of = |kind: &str| {
            let named = |line: &'static str| {
                let mut cells = line.split('\t');
                (cells.next() == Some(kind)).then_some(())?;
                Some((cells.next()?, Lang::from_name(cells.next()?)?))
            };
            text.lines().filter_map(named).collect()
        };
        Languages {
            tags: of("tag"),
            files: of("file"),
        }
    }
}

/// The language a fence names. Its tag is a language's id, never a file extension.
pub(crate) fn tagged(tag: &str) -> Option<Lang> {
    LANGUAGES.tags.get(tag.trim().to_lowercase().as_str()).copied()
}

/// The language of a file, by its name (`getFiletypeFromFileName`): the whole
/// name, then what follows its last two dots, then its last.
pub(crate) fn of_file(path: &str) -> Option<Lang> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let files = &LANGUAGES.files;
    let last = name.rfind('.');
    let two = last.and_then(|last| name[..last].rfind('.'));
    let after = |dot: Option<usize>| files.get(&name[dot? + 1..]);
    files.get(name).or_else(|| after(two)).or_else(|| after(last)).copied()
}

/// A word or a mark, and the token it stands in.
#[derive(Clone, Copy)]
struct Piece {
    start: u32,
    end: u32,
    token: Token,
    /// What the table knows it as: 0 where no rule names it.
    text: u32,
    word: bool,
    brace: bool,
}

/// The words and marks of `code`, blanks left out.
fn pieces(code: &str, tokens: &[(Range<usize>, Token)]) -> Vec<Piece> {
    let mut out = Vec::with_capacity(tokens.len() * 2);
    let in_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut cut = |range: Range<usize>, token: Token| {
        let part = &code[range.clone()];
        let mut chars = part.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            if c.is_whitespace() {
                continue;
            }
            let word = in_word(c);
            while word && chars.next_if(|(_, c)| in_word(*c)).is_some() {}
            let end = chars.peek().map_or(part.len(), |(at, _)| *at);
            let text = &part[at..end];
            out.push(Piece {
                start: (range.start + at) as u32,
                end: (range.start + end) as u32,
                token,
                text: TABLE.words.get(text).copied().unwrap_or(0),
                word,
                brace: matches!(c, '{' | '}'),
            });
        }
    };
    let mut at = 0;
    for (range, token) in tokens {
        cut(at..range.start.max(at), Token::NONE);
        cut(range.clone(), *token);
        at = range.end;
    }
    cut(at..code.len(), Token::NONE);
    out
}

#[derive(Clone, Copy)]
struct Rule {
    ink: Ink,
    score: u16,
}

struct Table {
    themes: Vec<(&'static str, Chrome)>,
    pigments: Vec<Pigment>,
    /// An ink's pigment in each theme, counted from 1; 0 is the theme's own text.
    palettes: Vec<[u16; INKS]>,
    langs: HashMap<&'static str, u32>,
    words: HashMap<&'static str, u32>,
    rules: HashMap<u64, Rule>,
    tokens: Vec<TokenFacts>,
    edge: u32,
    same: u32,
    /// What the `? :` of a choice is painted, a `<` or `>` round types, and one
    /// between two numbers.
    ask: Option<Ink>,
    ask_in_jsx: Option<Ink>,
    angle: Option<Ink>,
    compare: Option<Ink>,
    shift: Option<Ink>,
}

#[derive(Clone, Copy)]
struct TokenFacts {
    word: u32,
    prose: bool,
    keyword: bool,
}

/// Any language's rules, for a token its own have none for.
const ANY: &str = "*";

fn key(lang: u32, token: Token, shape: u8, a: u32, b: u32) -> u64 {
    (u64::from(lang) << 56)
        | ((token.index() as u64) << 48)
        | (u64::from(shape) << 40)
        | (u64::from(a) << 20)
        | u64::from(b)
}

fn hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    let nibble = |shift: u32| ((n >> shift) & 0xf) * 0x11;
    match digits.len() {
        3 => Some(Color::srgb(nibble(8) << 16 | nibble(4) << 8 | nibble(0))),
        6 => Some(Color::srgb(n)),
        8 => Some(Color::srgb(n >> 8).alpha((n & 0xff) as f32 / 255.0)),
        _ => None,
    }
}

impl Table {
    fn read(text: &'static str) -> Table {
        let mut words: HashMap<&'static str, u32> = HashMap::new();
        fn id(words: &mut HashMap<&'static str, u32>, word: &'static str) -> u32 {
            let next = words.len() as u32 + 1;
            *words.entry(word).or_insert(next)
        }
        let (edge, same, bare) = (id(&mut words, "^"), id(&mut words, "."), id(&mut words, "w"));
        let tokens = Token::all()
            .map(|token| {
                let name = token.name();
                let starts = |with: &[&str]| with.iter().any(|w| name.starts_with(w));
                TokenFacts {
                    word: if token == Token::NONE {
                        bare
                    } else {
                        id(&mut words, name)
                    },
                    prose: starts(&["string", "comment", "text", "title", "emphasis", "link", "markup"]),
                    keyword: starts(&["keyword"]),
                }
            })
            .collect();
        let mut table = Table {
            themes: Vec::new(),
            pigments: Vec::new(),
            palettes: Vec::new(),
            langs: HashMap::new(),
            words: HashMap::new(),
            rules: HashMap::new(),
            tokens,
            edge,
            same,
            ask: None,
            ask_in_jsx: None,
            angle: None,
            compare: None,
            shift: None,
        };
        let (mut lang, mut token) = (0, Token::NONE);
        for line in text.lines() {
            if let Some(theme) = line.strip_prefix("theme ") {
                let mut cells = theme.split(' ');
                let name = cells.next().unwrap_or_default();
                let mut colour = || cells.next().and_then(hex);
                let (bg, fg) = (colour().unwrap_or(Color::BLACK), colour().unwrap_or(Color::WHITE));
                let (added, deleted) = (colour(), colour());
                table.themes.push((name, Chrome { bg, fg, added, deleted }));
            } else if let Some(inks) = line.strip_prefix("inks ") {
                let pigment = |ink: &str| {
                    let (colour, style) = ink.split_once('/').unwrap_or((ink, "0"));
                    Pigment {
                        colour: hex(colour),
                        style: style.parse().unwrap_or_default(),
                    }
                };
                table.pigments = inks.split(' ').map(pigment).collect();
            } else if let Some(palette) = line.strip_prefix("c ") {
                let mut cells = palette.split(' ');
                table.palettes.push(std::array::from_fn(|_| {
                    let cell = cells.next().unwrap_or("-");
                    u16::from_str_radix(cell, 36).map_or(0, |at| at + 1)
                }));
            } else if let Some(name) = line.strip_prefix("lang ") {
                let next = table.langs.len() as u32;
                lang = *table.langs.entry(name).or_insert(next);
            } else if let Some(name) = line.strip_prefix("token ") {
                token = Token::from_name(name).unwrap_or(Token::NONE);
            } else if let Some((rule, value)) = line.rsplit_once('\t') {
                let mut cells = rule.split('\t');
                let shape = cells.next().and_then(|s| s.bytes().next()).unwrap_or_default();
                let mut word = || cells.next().map_or(0, |w| id(&mut words, w));
                let (a, b) = (word(), word());
                let Some((ink, score)) = value.split_once(' ') else {
                    continue;
                };
                let (Ok(ink), Ok(score)) = (u16::from_str_radix(ink, 36), score.parse()) else {
                    continue;
                };
                table
                    .rules
                    .insert(key(lang, token, shape, a, b), Rule { ink: Ink(ink), score });
            }
        }
        let (opens, asks) = (id(&mut words, "<"), id(&mut words, "?"));
        let operator = |lang, shape, word| {
            let at = key(*table.langs.get(lang)?, Token::from_name("operator")?, shape, word, 0);
            Some(table.rules.get(&at)?.ink)
        };
        // The rows closest to what Shiki gives each across this repo's own files.
        (table.ask, table.ask_in_jsx) = (operator("javascript", b'=', asks), operator("tsx", b'=', asks));
        (table.angle, table.compare) = (operator("tsx", b'=', opens), operator("javascript", b'=', opens));
        table.shift = operator("typescript", b'*', 0);
        table.words = words;
        table
    }

    /// What `list[i]` is painted. `shapes` and `choose` in `scripts/colours.mjs`
    /// are the same rules; keep them so, order included.
    fn pick(&self, lang: &str, list: &[Piece], i: usize) -> Option<Ink> {
        let piece = &list[i];
        let facts = self.tokens[piece.token.index()];
        let beside = |by: isize| {
            let Some(p) = i.checked_add_signed(by).and_then(|j| list.get(j)) else {
                return self.edge;
            };
            let other = self.tokens[p.token.index()];
            if facts.prose && p.token == piece.token && !p.brace {
                self.same
            } else if !p.word || other.keyword {
                p.text
            } else {
                other.word
            }
        };
        let any = || self.rules.get(&key(*self.langs.get(ANY)?, piece.token, b'*', 0, 0));
        let Some(&lang) = self.langs.get(lang) else {
            return any().map(|rule| rule.ink);
        };
        let mut best: Option<Rule> = None;
        // A neighbour no rule names is 0, which no rule has in that place.
        let mut take = |shape: u8, a: u32, b: u32| {
            if let Some(rule) = self.rules.get(&key(lang, piece.token, shape, a, b))
                && best.is_none_or(|best| rule.score > best.score + MARGIN)
            {
                best = Some(*rule);
            }
        };
        let (before, after) = (beside(-1), beside(1));
        let said = !(facts.prose && piece.word);
        take(b'*', 0, 0);
        if said {
            take(b'=', piece.text, 0);
        }
        take(b'>', after, 0);
        take(b'<', before, 0);
        take(b'~', before, after);
        take(b'}', after, beside(2));
        take(b'{', before, beside(-2));
        if said {
            take(b'+', piece.text, after);
            take(b'-', piece.text, before);
        }
        best.or_else(|| any().copied()).map(|rule| rule.ink)
    }
}

#[cfg(test)]
impl Table {
    fn size() -> (usize, usize) {
        (TABLE.rules.len(), TABLE.words.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_whole() {
        let text = include_str!("colours.txt");
        let is_rule = |line: &&str| line.contains('\t');
        let (rules, words) = Table::size();
        assert_eq!(rules, text.lines().filter(is_rule).count());
        assert!(words < 1 << 20, "a word's id has 20 bits");
        assert!(TABLE.langs.len() < 256);
        assert_eq!(TABLE.themes.len(), INKS);
        let deepest = TABLE.palettes.iter().flatten().max().copied();
        assert!(deepest.is_some_and(|at| at as usize <= TABLE.pigments.len()));
        assert!(
            TABLE
                .rules
                .values()
                .all(|rule| (rule.ink.0 as usize) < TABLE.palettes.len())
        );
    }

    #[test]
    fn a_style_with_no_colour_keeps_the_themes_text() {
        let theme = ThemeAt::named("rose-pine-moon").unwrap();
        let code = "const PAGE = 20;";
        let paint = Paint::new(tagged("ts"), code);
        let word = |word: &str| {
            let start = code.find(word).unwrap();
            let (run, ink) = paint.on(start..start + word.len()).next().unwrap();
            theme.paint(run, ink)
        };
        assert_eq!(word("PAGE").color, Some(theme.chrome().fg));
        assert!(word("PAGE").italic);
        assert!(!word("const").italic);
    }

    #[test]
    fn paints_what_shiki_paints() {
        let samples: Vec<serde_json::Value> = serde_json::from_str(include_str!("../fixtures/shiki.json")).unwrap();
        for sample in &samples {
            let text = |key: &str| sample[key].as_str().unwrap();
            let (code, theme) = (text("code"), ThemeAt::named(text("theme")).unwrap());
            let paint = Paint::new(tagged(text("lang")), code);
            let (mut at, mut same, mut all) = (0, 0, 0);
            for token in sample["tokens"].as_array().unwrap() {
                let content = token[0].as_str().unwrap();
                let start = at + code[at..].find(content).unwrap();
                at = start + content.len();
                let (colour, style) = (hex(token[1].as_str().unwrap()), token[2].as_u64().unwrap() as u8);
                for (i, _) in content.char_indices().filter(|(_, c)| !c.is_whitespace()) {
                    let here = paint.on(start + i..start + i + 1).next();
                    let ours = here.map_or(Pigment::default(), |(_, ink)| theme.pigment(ink));
                    all += 1;
                    same += u32::from(ours.colour.or(Some(theme.chrome().fg)) == colour && ours.style == style);
                }
            }
            let share = f64::from(same) / f64::from(all);
            // Night Owl slants a name by scopes our tokens do not tell apart.
            let least = if text("theme") == "night-owl" { 0.84 } else { 0.94 };
            assert!(share > least, "{} in {}: {share:.3}", text("lang"), text("theme"));
        }
    }

    #[test]
    fn marks_no_neighbour_tells_apart_are_painted_by_their_place() {
        let inks = |tag, code: &str, mark: &str| -> Vec<Option<Ink>> {
            let paint = Paint::new(tagged(tag), code);
            code.match_indices(mark)
                .map(|(at, _)| paint.on(at..at + mark.len()).next().map(|(_, ink)| ink))
                .collect()
        };
        let all = |tag, code: &str, mark: &str, want: Option<Ink>| {
            let found = inks(tag, code, mark);
            assert!(
                want.is_some() && !found.is_empty() && found.iter().all(|ink| *ink == want),
                "{mark} of {code} in {tag}"
            );
        };
        for tag in ["ts", "tsx"] {
            for code in [
                "const a = one === 'x' ? b : (c as D | null) ? 'e' : f;",
                "const a = here === LOCAL ? b : c;",
                "const a = b\n  ? c\n  : d;",
                "type A = T extends U ? X : Y;",
            ] {
                let asks = inks(tag, code, "?");
                assert!([TABLE.ask, TABLE.ask_in_jsx].contains(&asks[0]), "{code} in {tag}");
                assert_eq!(inks(tag, code, ":"), asks, "{code} in {tag}");
            }
            for code in [
                "const a = { b: 2 };",
                "type A = { b?: string; c?(d: E): F };",
                "f(a\n  ?.b, { c: d });",
            ] {
                assert!(
                    inks(tag, code, ":").iter().all(|ink| *ink != TABLE.ask),
                    "{code} in {tag}"
                );
            }
            let chain = "const a = { b: c\n ? d\n ?.e\n : f,\n g: 3 };";
            let (asks, colons) = (inks(tag, chain, "?"), inks(tag, chain, ":"));
            assert_eq!(colons[1], asks[0], "{tag}");
            assert_eq!(colons[2], colons[0], "a key after an optional call in {tag}");

            for code in [
                "const m: Map<string, Set<A | null>> = new Map<string, B>();",
                "const [a, b] = useState<{ c: D; e: F }>(null);",
                "const g = useRef<\n  A,\n  B\n>(null);",
                "class A<B>extends C<D>{}",
                "let a: Array<-1>;",
            ] {
                all(tag, code, "<", TABLE.angle);
                all(tag, code, ">", TABLE.angle);
            }
            for code in [
                "if (a < b && c > d) g();",
                "for(let i=0;i<n;i++)if(a>b)c=1;",
                "f(a<b, c>d);",
                "if (a<b && c>(d)) g();",
            ] {
                all(tag, code, "<", TABLE.compare);
                all(tag, code, ">", TABLE.compare);
            }
        }
        all("ts", "const a = (<any>b).c;", "<", TABLE.angle);
        all("ts", "const a = (1 << 2) + (b<<c);", "<", TABLE.shift);
        all("ts", "const a = (b >> 2) + (c >>> 0);", ">", TABLE.shift);
        // As Shiki has them, where the table's likelier rows are wrong.
        let night = ThemeAt::named("tokyo-night").unwrap();
        assert_eq!(night.pigment(TABLE.compare.unwrap()).colour, hex("#bb9af7"));
        assert_eq!(night.pigment(TABLE.shift.unwrap()).colour, hex("#89ddff"));
        let light = ThemeAt::named("one-light").unwrap();
        let jsx = inks("tsx", "const a = <B c={d === e ? 'f' : 'g'} />;", ":")[0];
        assert_eq!(light.pigment(jsx.unwrap()).colour, None, "the theme's plain ink");
        let dark = ThemeAt::named("pierre-dark").unwrap();
        let null = inks("json", "{\"a\": null}", "null")[0].unwrap();
        assert_eq!(dark.pigment(null).colour, hex("#68cdf2"));
    }

    #[test]
    fn a_markdown_files_front_matter_is_painted_as_yaml() {
        let line = "description: How to cut a release of acme-web";
        let inks = |tag, code: &str| {
            let at = code.find(line).unwrap();
            Paint::new(tagged(tag), code)
                .on(at..at + line.len())
                .collect::<Vec<_>>()
        };
        let yaml = inks("yaml", line);
        let said: Vec<_> = yaml.iter().filter(|(run, _)| run.start > 13).collect();
        assert!(said.len() > 5 && said.iter().all(|(_, ink)| *ink == said[0].1));
        assert_eq!(inks("md", &format!("---\nname: release\n{line}\n---\n1. Bump\n")), yaml);
        assert_ne!(inks("md", &format!("---\nname: release\n---\n{line}\n")), yaml);
    }

    #[test]
    fn a_file_is_read_by_its_name() {
        let name = |path| of_file(path).map(Lang::name);
        assert_eq!(name("src/App.tsx"), Some("tsx"));
        assert_eq!(name("a/b.d/Cargo.toml"), Some("toml"));
        assert_eq!(name("run.sh"), Some("shellscript"));
        assert_eq!(name("Dockerfile"), name("x.dockerfile"));
        assert_eq!(name("LICENSE"), None);
        assert_eq!(name("notes.nope"), None);
    }

    #[test]
    fn a_fence_is_read_by_its_tag() {
        let name = |tag| tagged(tag).map(Lang::name);
        assert_eq!(name(" TypeScript "), Some("typescript"));
        assert_eq!(name("rust"), Some("rust"));
        assert_eq!(name("rs"), Some("rust"));
        assert_eq!(name("nope"), None);
        assert_eq!(name(""), None);
    }

    #[test]
    fn a_files_long_lines_stay_plain_and_a_fences_do_not() {
        let rust = tagged("rust");
        let line = |len: usize| format!("let a = \"{}\";", "x".repeat(len - 11));
        for (len, plain) in [(MAX_LINE - 1, false), (MAX_LINE, true)] {
            let long = line(len) + "\nlet b = 1;\n";
            let paint = Paint::of_file(rust, &long);
            assert_eq!(paint.on(0..len).count() == 0, plain, "{len}");
            assert!(paint.on(len + 1..long.len()).count() > 0);
            assert!(Paint::new(rust, &long).on(0..len).count() > 0);
        }
    }

    #[test]
    fn a_line_starts_from_nothing() {
        let code = "/* one\ntwo */ let a = 1;";
        let paint = Paint::new(tagged("rust"), code);
        let second: Vec<_> = paint.on(7..code.len()).collect();
        assert_eq!(second[0].0.start, 0);
        assert!(second.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    }
}
