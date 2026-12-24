//! Just enough CSS to read App.css's custom properties: which blocks apply to an
//! element, layers and weight and inheritance included, then `var()`, `oklch()`,
//! `#hex`, `color-mix()` and one-product `calc()`. Anything else a value or a
//! selector holds resolves to nothing, not to a guess.

use std::collections::HashMap;

use rune::{Color, Shadow};

/// The stylesheet's blocks, in order.
pub struct Rules(Vec<Rule>);

struct Rule {
    layer: Layer,
    /// Every selector the block answers to, its nesting written out.
    selectors: Vec<String>,
    decls: Vec<(String, String)>,
}

/// Later beats earlier whatever the selectors weigh; what is in no layer beats them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Theme,
    Base,
    Utilities,
    None,
}

impl Rules {
    pub fn parse(css: &str) -> Rules {
        let css = strip_comments(css);
        let mut rules: Vec<Rule> = Vec::new();
        // The open blocks, as indexes into `rules`.
        let mut open: Vec<usize> = Vec::new();
        let mut buf = String::new();
        let mut parens = 0;
        for ch in css.chars() {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                _ => {}
            }
            match ch {
                '{' => {
                    rules.push(nest(open.last().map(|&i| &rules[i]), &squeeze(&buf)));
                    open.push(rules.len() - 1);
                    buf.clear();
                }
                '}' => {
                    declare(&mut rules, &open, &buf);
                    open.pop();
                    buf.clear();
                }
                ';' if parens == 0 => {
                    declare(&mut rules, &open, &buf);
                    buf.clear();
                }
                _ => buf.push(ch),
            }
        }
        Rules(rules)
    }
}

/// An empty block headed `head` inside `parent`. One no element can match (a
/// keyframe, a media query) gets no selectors.
fn nest(parent: Option<&Rule>, head: &str) -> Rule {
    let layer = parent.map_or(Layer::None, |p| p.layer);
    let outer = parent.map_or(&[][..], |p| &p.selectors);
    let (layer, selectors) = match head {
        "@layer base" => (Layer::Base, Vec::new()),
        "@layer utilities" => (Layer::Utilities, Vec::new()),
        "@theme inline" => (Layer::Theme, vec!["body".to_string()]),
        _ if head.starts_with('@') || parent.is_some_and(|p| p.selectors == [NOTHING]) => {
            (layer, vec![NOTHING.to_string()])
        }
        _ => {
            let own = split_top(head, ',');
            let nested = |o: &String| {
                let inside = |s: &&str| match s.contains('&') {
                    true => s.replace('&', o),
                    false => format!("{o} {s}"),
                };
                own.iter().map(inside).collect::<Vec<_>>()
            };
            let selectors = if outer.is_empty() {
                own.iter().map(|s| s.to_string()).collect()
            } else {
                outer.iter().flat_map(nested).collect()
            };
            (layer, selectors)
        }
    };
    Rule {
        layer,
        selectors,
        decls: Vec::new(),
    }
}

/// Stands for a selector that never matches.
const NOTHING: &str = "::none";

fn declare(rules: &mut [Rule], open: &[usize], decl: &str) {
    let (Some(&i), Some((name, value))) = (open.last(), decl.split_once(':')) else {
        return;
    };
    rules[i].decls.push((name.trim().to_string(), squeeze(value)));
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..].find("*/").map_or("", |end| &rest[start + end + 2..]);
    }
    out.push_str(rest);
    out
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An element, as far as a selector can tell one from another.
#[derive(Clone, Debug, Default)]
pub struct Node {
    pub tag: &'static str,
    pub classes: Vec<&'static str>,
    pub attrs: Vec<(&'static str, &'static str)>,
}

/// How strongly a selector matches: classes, attributes and pseudo-classes, then tags.
type Weight = (u32, u32);

/// `compound` (`html[data-x]:not([data-y])`) against one element.
fn compound(mut rest: &str, node: &Node) -> Option<Weight> {
    let mut weight = (0, 0);
    while let Some(first) = rest.chars().next() {
        let tail = &rest[1..];
        if first == '[' {
            let (attr, after) = tail.split_once(']')?;
            let (name, want) = match attr.split_once('=') {
                Some((name, value)) => (name, Some(value.trim_matches('"'))),
                None => (attr, None),
            };
            let (name, one_word) = name.strip_suffix('~').map_or((name, false), |n| (n, true));
            let (_, has) = node.attrs.iter().find(|(n, _)| *n == name)?;
            let hit = match want {
                Some(w) if one_word => has.split_whitespace().any(|h| h == w),
                Some(w) => w == *has,
                None => true,
            };
            if !hit {
                return None;
            }
            weight.0 += 1;
            rest = after;
        } else if let Some(after) = rest.strip_prefix(":not(") {
            let (inner, after) = after.split_once(')')?;
            // What is not understood matches nothing, and must not turn into a yes here.
            let unknown =
                inner.contains([',', ' ', ':']) || ["^=", "$=", "*=", "|="].iter().any(|op| inner.contains(op));
            if unknown || compound(inner, node).is_some() {
                return None;
            }
            // `:not()` weighs what is in it, matched or not, and only ever holds one here.
            weight.0 += 1;
            rest = after;
        } else {
            let from = usize::from(!first.is_alphabetic());
            let end = rest[from..].find(['[', ':', '.']).map_or(rest.len(), |i| from + i);
            let (word, after) = rest.split_at(end);
            let hit = match first {
                '.' => node.classes.contains(&&word[1..]),
                ':' => word == ":root" && node.tag == "html",
                _ => word == node.tag,
            };
            if !hit {
                return None;
            }
            if first.is_alphabetic() {
                weight.1 += 1;
            } else {
                weight.0 += 1;
            }
            rest = after;
        }
    }
    Some(weight)
}

/// `selector` against the last of `line`, an element under its ancestors.
fn matches(selector: &str, line: &[Node]) -> Option<Weight> {
    let mut parts = split_top(selector, ' ').into_iter().rev();
    let (node, mut above) = line.split_last()?;
    let mut weight = compound(parts.next()?, node)?;
    for part in parts {
        let more = loop {
            let (node, rest) = above.split_last()?;
            above = rest;
            if let Some(more) = compound(part, node) {
                break more;
            }
        };
        weight = (weight.0 + more.0, weight.1 + more.1);
    }
    Some(weight)
}

type Props = HashMap<String, String>;

/// What the stylesheet sets on an element and on each of its ancestors.
///
/// Kept apart because an alias resolves where it is declared: `--accent` is
/// `--muted` on `<html>`, so glass swapping `--muted` on `<body>` leaves it alone.
#[derive(Clone)]
pub struct Sheet {
    levels: Vec<Props>,
}

impl Sheet {
    /// The properties of the last of `line`, inheriting from the rest.
    pub fn resolve(rules: &Rules, line: &[Node]) -> Sheet {
        let levels = (1..=line.len()).map(|n| cascade(rules, &line[..n])).collect();
        Sheet { levels }
    }

    /// The same for `node` inside this sheet's own element, whose line is `line`.
    pub fn inside(&self, rules: &Rules, line: &[Node], node: Node) -> Sheet {
        let mut line = line.to_vec();
        line.push(node);
        let mut sheet = self.clone();
        sheet.levels.push(cascade(rules, &line));
        sheet
    }

    /// Sets a property on the element itself, as an inline style does.
    pub fn set(&mut self, name: &str, value: &str) {
        if let Some(own) = self.levels.last_mut() {
            own.insert(name.into(), value.into());
        }
    }

    /// The nearest declaration of `name` at or above `level`, and where it was made.
    fn find(&self, name: &str, level: usize) -> Option<(&str, usize)> {
        let at = (0..=level).rev().find(|&l| self.levels[l].contains_key(name))?;
        Some((&self.levels[at][name], at))
    }

    fn own(&self) -> usize {
        self.levels.len() - 1
    }

    /// The text of a custom property, wherever it is inherited from.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.find(name, self.own()).map(|(value, _)| value)
    }

    /// A property set on the element itself, not inherited: its `background`.
    pub fn own_color(&self, name: &str) -> Option<Color> {
        self.eval_color(self.levels[self.own()].get(name)?, self.own(), 0)
    }

    /// The value of a custom property that is a colour.
    pub fn color(&self, name: &str) -> Option<Color> {
        let (value, level) = self.find(name, self.own())?;
        self.eval_color(value, level, 0)
    }

    /// A custom property that is a number, a percentage or a length, in points.
    pub fn number(&self, name: &str) -> Option<f32> {
        let (value, level) = self.find(name, self.own())?;
        length(value).or_else(|| self.eval_number(value, level))
    }

    /// A `box-shadow` property as its layers, first on top. Empty for `none`.
    pub fn shadow(&self, name: &str) -> Vec<Shadow> {
        let found = self.find(name, self.own());
        found
            .map(|(value, level)| self.eval_shadow(value, level, 0))
            .unwrap_or_default()
    }

    fn eval_shadow(&self, value: &str, level: usize, depth: u32) -> Vec<Shadow> {
        if depth > 8 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for one in split_top(value, ',') {
            if let Some(name) = call(one, "var") {
                if let Some((v, level)) = self.find(name.trim(), level) {
                    out.extend(self.eval_shadow(v, level, depth + 1));
                }
                continue;
            }
            let mut lengths = Vec::new();
            let mut color = None;
            let mut inset = false;
            for word in split_top(one, ' ') {
                if word == "inset" {
                    inset = true;
                } else if let Some(px) = length(word) {
                    lengths.push(px);
                } else {
                    color = self.eval_color(word, level, depth + 1);
                }
            }
            let (Some(color), &[x, y, ..]) = (color, lengths.as_slice()) else {
                continue;
            };
            let at = |i: usize| lengths.get(i).copied().unwrap_or(0.0);
            out.push(Shadow {
                x,
                y,
                blur: at(2),
                spread: at(3),
                color,
                inset,
            });
        }
        out
    }

    fn eval_color(&self, value: &str, level: usize, depth: u32) -> Option<Color> {
        // A cycle in the stylesheet would recurse for ever; no real chain is this long.
        if depth > 12 {
            return None;
        }
        let value = value.trim();
        match value {
            "transparent" => return Some(Color::TRANSPARENT),
            "black" => return Some(Color::BLACK),
            "white" => return Some(Color::WHITE),
            _ if value.starts_with('#') => return rune::hex(value),
            _ => {}
        }
        if let Some(args) = call(value, "var") {
            let (name, fallback) = match args.split_once(',') {
                Some((n, f)) => (n.trim(), Some(f)),
                None => (args.trim(), None),
            };
            return match self.find(name, level) {
                Some((v, level)) => self.eval_color(v, level, depth + 1),
                None => self.eval_color(fallback?, level, depth + 1),
            };
        }
        if let Some(args) = call(value, "oklch") {
            let (parts, alpha) = match args.split_once('/') {
                Some((p, a)) => (p, self.eval_number(a.trim(), level)?),
                None => (args, 1.0),
            };
            let n: Vec<f32> = split_top(parts, ' ')
                .into_iter()
                .map(|p| self.eval_number(p, level))
                .collect::<Option<_>>()?;
            let [l, c, h] = n[..] else { return None };
            return Some(oklch(l, c, h, alpha));
        }
        if let Some(args) = call(value, "color-mix") {
            let parts = split_top(args, ',');
            let [space, a, b] = parts[..] else { return None };
            let (a, pa) = self.mix_arm(a, level, depth)?;
            let (b, pb) = self.mix_arm(b, level, depth)?;
            let p = pa.or(pb.map(|p| 1.0 - p)).unwrap_or(0.5);
            return Some(if space.contains("srgb") {
                mix_srgb(a, p, b)
            } else {
                mix_oklab(a, p, b)
            });
        }
        None
    }

    fn mix_arm(&self, arm: &str, level: usize, depth: u32) -> Option<(Color, Option<f32>)> {
        let mut color = None;
        let mut share = None;
        for word in split_top(arm, ' ') {
            match self.eval_color(word, level, depth + 1) {
                Some(c) => color = Some(c),
                None => share = self.eval_number(word, level),
            }
        }
        Some((color?, share))
    }

    fn eval_number(&self, word: &str, level: usize) -> Option<f32> {
        if let Some(p) = word.strip_suffix('%') {
            return p.parse::<f32>().ok().map(|p| p / 100.0);
        }
        if let Some(name) = call(word, "var") {
            let (value, level) = self.find(name.trim(), level)?;
            return self.eval_number(value, level);
        }
        if let Some(product) = call(word, "calc") {
            let (a, b) = product.split_once('*')?;
            return Some(self.eval_number(a.trim(), level)? * self.eval_number(b.trim(), level)?);
        }
        word.parse().ok().or_else(|| length(word))
    }
}

/// What `rules` set on the last of `line`, the strongest last.
fn cascade(rules: &Rules, line: &[Node]) -> Props {
    let mut hits: Vec<(Layer, Weight, &Rule)> = rules
        .0
        .iter()
        .filter(|r| !r.decls.is_empty())
        .filter_map(|r| {
            let best = r.selectors.iter().filter_map(|s| matches(s, line)).max()?;
            Some((r.layer, best, r))
        })
        .collect();
    // Stable, so equal strength falls back to source order as CSS does.
    hits.sort_by_key(|&(layer, weight, _)| (layer, weight));
    let decls = hits.into_iter().flat_map(|(.., r)| &r.decls);
    decls.map(|(name, value)| (name.clone(), value.clone())).collect()
}

/// The arguments of `value` where the whole of it is one call to `name`.
fn call<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    value.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')
}

fn length(word: &str) -> Option<f32> {
    if word == "0" {
        return Some(0.0);
    }
    if let Some(rem) = word.strip_suffix("rem") {
        return rem.parse::<f32>().ok().map(|r| r * 16.0);
    }
    word.strip_suffix("px")?.parse().ok()
}

/// Splits outside parentheses, dropping empty pieces.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out.retain(|p| !p.is_empty());
    out
}

/// Clips each channel to sRGB as a browser does on an sRGB screen, rather than
/// mapping the gamut, which would move the greens and blues this app is drawn in.
pub fn oklch(l: f32, c: f32, h: f32, alpha: f32) -> Color {
    rune::oklcha(l, c, h, alpha)
}

/// Premultiplied, as CSS mixes, so mixing toward `transparent` keeps the hue.
pub fn mix_oklab(a: Color, p: f32, b: Color) -> Color {
    Color::from_oklab(blend(a.to_oklab(), p, b.to_oklab()))
}

fn mix_srgb(a: Color, p: f32, b: Color) -> Color {
    use rune::color::{srgb_decode, srgb_encode};
    let encoded = |c: Color| [srgb_encode(c.r), srgb_encode(c.g), srgb_encode(c.b), c.a];
    let [r, g, b, a] = blend(encoded(a), p, encoded(b));
    Color {
        r: srgb_decode(r),
        g: srgb_decode(g),
        b: srgb_decode(b),
        a,
    }
}

fn blend(x: [f32; 4], p: f32, y: [f32; 4]) -> [f32; 4] {
    let q = 1.0 - p;
    let alpha = x[3] * p + y[3] * q;
    if alpha == 0.0 {
        return [0.0; 4];
    }
    let ch = |i: usize| (x[i] * x[3] * p + y[i] * y[3] * q) / alpha;
    [ch(0), ch(1), ch(2), alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_refuses_only_what_it_understands() {
        let of = |notch| Node {
            tag: "div",
            attrs: vec![("data-notch", notch)],
            ..Node::default()
        };
        let hit = |selector: &str, notch| compound(selector, &of(notch)).is_some();
        let not_left = "[data-notch]:not([data-notch~=\"left\"])";
        assert!(hit(not_left, "right"));
        assert!(!hit(not_left, "left") && !hit(not_left, "left right"));
        assert!(hit("[data-notch~=\"right\"]", "left right"));
        assert!(!hit("[data-notch=\"right\"]", "left right"));
        // A selector this reader does not know sets nothing, either way round.
        for unknown in [":not(:hover)", ":not(.a, .b)", ":not([data-notch^=\"l\"])", ":hover"] {
            assert!(!hit(unknown, "left"), "{unknown}");
        }
    }
}
