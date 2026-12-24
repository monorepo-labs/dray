//! Just enough CSS to read App.css's custom properties: which blocks apply to a
//! palette and mode, `var()`, `oklch()`, `#hex`, `color-mix()` and one-product
//! `calc()`. Anything else a value holds resolves to nothing, not to a guess.

use std::collections::HashMap;

use rune::{Color, Shadow};

/// The stylesheet's blocks, in order.
pub struct Rules(Vec<Rule>);

struct Rule {
    /// Enclosing selectors, outermost first.
    path: Vec<String>,
    decls: Vec<(String, String)>,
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
                    let mut path = open.last().map(|&i| rules[i].path.clone()).unwrap_or_default();
                    path.push(squeeze(&buf));
                    rules.push(Rule {
                        path,
                        decls: Vec::new(),
                    });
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

/// The custom properties as one palette and mode sees them.
pub struct Sheet {
    root: HashMap<String, String>,
    /// Declarations inside a nested selector, e.g. `.user-bubble`.
    scoped: HashMap<(String, String), String>,
}

/// How strongly a document-level selector matches, or `None` where it doesn't.
fn specificity(selector: &str, palette: &str, dark: bool, glass: bool) -> Option<u32> {
    if selector == ":root" {
        return Some(1);
    }
    let mut rest = selector;
    let mut strength = 0;
    while !rest.is_empty() {
        let inner = rest.strip_prefix('[')?;
        let (attr, tail) = inner.split_once(']')?;
        let mode = if dark { "dark" } else { "light" };
        let hit = match attr.split_once('=') {
            Some(("data-theme", v)) => v.trim_matches('"') == palette,
            Some(("data-mode", v)) => v.trim_matches('"') == mode,
            None => attr == "data-transparency" && glass,
            _ => false,
        };
        if !hit {
            return None;
        }
        strength += 1;
        rest = tail;
    }
    Some(strength)
}

impl Sheet {
    pub fn resolve(rules: &Rules, palette: &str, dark: bool, glass: bool) -> Sheet {
        let mut matched: Vec<(u32, &Rule)> = rules
            .0
            .iter()
            .filter_map(|r| {
                let best = r.path[0]
                    .split(", ")
                    .filter_map(|s| specificity(s, palette, dark, glass))
                    .max()?;
                Some((best, r))
            })
            .collect();
        // Stable, so equal strength falls back to source order as CSS does.
        matched.sort_by_key(|(strength, _)| *strength);
        let mut sheet = Sheet {
            root: HashMap::new(),
            scoped: HashMap::new(),
        };
        for (_, rule) in matched {
            for (name, value) in &rule.decls {
                match rule.path.get(1) {
                    None => drop(sheet.root.insert(name.clone(), value.clone())),
                    Some(scope) => {
                        drop(sheet.scoped.insert((scope.clone(), name.clone()), value.clone()));
                    }
                }
            }
        }
        sheet
    }

    pub fn color(&self, name: &str) -> Option<Color> {
        self.eval_color(self.root.get(name)?, 0)
    }

    pub fn scoped(&self, scope: &str, name: &str) -> Option<Color> {
        self.eval_color(self.scoped.get(&(scope.to_string(), name.to_string()))?, 0)
    }

    pub fn shadow(&self, name: &str) -> Vec<Shadow> {
        self.root.get(name).map(|v| self.eval_shadow(v, 0)).unwrap_or_default()
    }

    fn eval_shadow(&self, value: &str, depth: u32) -> Vec<Shadow> {
        if depth > 8 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for one in split_top(value, ',') {
            if let Some(name) = var_name(one) {
                if let Some(v) = self.root.get(name) {
                    out.extend(self.eval_shadow(v, depth + 1));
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
                    color = self.eval_color(word, depth + 1);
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

    fn eval_color(&self, value: &str, depth: u32) -> Option<Color> {
        // A cycle in the stylesheet would recurse for ever; no real chain is this long.
        if depth > 12 {
            return None;
        }
        let value = value.trim();
        if value == "transparent" {
            return Some(Color::TRANSPARENT);
        }
        if value == "black" {
            return Some(Color::BLACK);
        }
        if value == "white" {
            return Some(Color::WHITE);
        }
        if value.starts_with('#') {
            return rune::hex(value);
        }
        if let Some(args) = call(value, "var") {
            let (name, fallback) = match args.split_once(',') {
                Some((n, f)) => (n.trim(), Some(f)),
                None => (args.trim(), None),
            };
            return match self.root.get(name) {
                Some(v) => self.eval_color(v, depth + 1),
                None => self.eval_color(fallback?, depth + 1),
            };
        }
        if let Some(args) = call(value, "oklch") {
            let (parts, alpha) = match args.split_once('/') {
                Some((p, a)) => (p, self.number(a.trim())?),
                None => (args, 1.0),
            };
            let n: Vec<f32> = split_top(parts, ' ')
                .into_iter()
                .map(|p| self.number(p))
                .collect::<Option<_>>()?;
            let [l, c, h] = n[..] else { return None };
            return Some(oklch(l, c, h, alpha));
        }
        if let Some(args) = call(value, "color-mix") {
            let parts = split_top(args, ',');
            let [space, a, b] = parts[..] else { return None };
            let (a, pa) = self.mix_arm(a, depth)?;
            let (b, pb) = self.mix_arm(b, depth)?;
            let p = pa.or(pb.map(|p| 1.0 - p)).unwrap_or(0.5);
            return Some(if space.contains("srgb") {
                mix_srgb(a, p, b)
            } else {
                mix_oklab(a, p, b)
            });
        }
        None
    }

    fn mix_arm(&self, arm: &str, depth: u32) -> Option<(Color, Option<f32>)> {
        let mut color = None;
        let mut share = None;
        for word in split_top(arm, ' ') {
            match word.strip_suffix('%').and_then(|p| p.parse::<f32>().ok()) {
                Some(p) => share = Some(p / 100.0),
                None => color = self.eval_color(word, depth + 1),
            }
        }
        Some((color?, share))
    }

    fn number(&self, word: &str) -> Option<f32> {
        if let Some(p) = word.strip_suffix('%') {
            return p.parse::<f32>().ok().map(|p| p / 100.0);
        }
        if let Some(name) = var_name(word) {
            return self.number(self.root.get(name)?);
        }
        if let Some(product) = call(word, "calc") {
            let (a, b) = product.split_once('*')?;
            return Some(self.number(a.trim())? * self.number(b.trim())?);
        }
        word.parse().ok()
    }
}

fn var_name(word: &str) -> Option<&str> {
    call(word.trim(), "var").filter(|a| !a.contains(',')).map(str::trim)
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
