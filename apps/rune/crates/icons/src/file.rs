use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{El, Icon, Pixels, el, icon};

/// `name<tab>svg` and `kind key<tab>name`, both sorted, written by `scripts/icons.mjs`.
const GLYPHS: &str = include_str!("files/glyphs.txt");
const NAMES: &str = include_str!("files/names.txt");

/// What a plain JavaScript object answers to before anything is put in it.
/// React looks names up in one, so a file called `constructor` finds a function
/// there, asks for a picture by that name and shows an empty slot.
const OBJECT_KEYS: [&str; 12] = [
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// The Material glyph for a path: a React mark on `.tsx`, a plain sheet for
/// anything unknown. `None` for the few names React draws nothing for.
///
/// `dir` asks for the folder's, since `src` is as good a file name as a folder's.
pub fn file_glyph(path: &str, dir: bool) -> Option<&'static Icon> {
    glyphs().get(name_of(path, dir)?)
}

/// [`file_glyph`] in its own colours, `size` square (`FileIcon.tsx`). Colour is
/// why it is there: it says a file's type before its name is read.
pub fn file_icon(path: &str, dir: bool, size: f32) -> El {
    match file_glyph(path, dir) {
        Some(glyph) => icon(glyph, size),
        None => el().size(size, size),
    }
    .shrink_by(0.0)
    .a11y_hidden()
}

/// [`file_glyph`] as a picture, for a field's chip, which takes no icon.
pub fn file_pixels(path: &str, dir: bool) -> Option<Pixels> {
    /// Sharp at 16px on a 3x screen, with room to spare.
    const SIDE: u32 = 64;
    thread_local! {
        static DRAWN: RefCell<HashMap<&'static str, Option<Pixels>>> = RefCell::default();
    }
    let glyph = file_glyph(path, dir)?;
    DRAWN.with_borrow_mut(|drawn| {
        let draw = || {
            let svg = glyph
                .body
                .replacen("<svg", r#"<svg xmlns="http://www.w3.org/2000/svg""#, 1);
            let (w, h, rgba) = rune::image::svg_rgba(svg.as_bytes(), SIDE).ok()?;
            Some(Pixels::from_rgba(w, h, rgba))
        };
        drawn.entry(glyph.name).or_insert_with(draw).clone()
    })
}

fn glyphs() -> &'static HashMap<&'static str, Icon> {
    static READ: OnceLock<HashMap<&'static str, Icon>> = OnceLock::new();
    READ.get_or_init(|| {
        let line = |l: &'static str| l.split_once('\t').map(|(name, svg)| (name, Icon::svg(name, svg)));
        GLYPHS.lines().filter_map(line).collect()
    })
}

fn names() -> &'static HashMap<&'static str, &'static str> {
    static READ: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    READ.get_or_init(|| NAMES.lines().filter_map(|l| l.split_once('\t')).collect())
}

/// `vscode-material-icons`' own order: the whole name, the name in lower case,
/// what follows the first dot, what follows the last.
fn name_of(path: &str, dir: bool) -> Option<&'static str> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let mut buf = String::with_capacity(file.len() + 1);
    // `None`: not there. `Some(None)`: JavaScript's own, which has no picture.
    let mut look = |kind: char, key: &str| -> Option<Option<&'static str>> {
        buf.clear();
        buf.push(kind);
        buf.push_str(key);
        match names().get(buf.as_str()) {
            Some(name) => Some(Some(*name)),
            None => OBJECT_KEYS.contains(&key).then_some(None),
        }
    };
    let lower = file.to_lowercase();
    if dir {
        return look('d', file).or_else(|| look('d', &lower)).unwrap_or(Some("folder"));
    }
    let suffix = file.split_once('.').map_or(file, |(_, rest)| rest);
    let extension = file.rsplit_once('.').map_or(file, |(_, rest)| rest);
    look('n', file)
        .or_else(|| look('n', &lower))
        .or_else(|| look('x', suffix))
        .or_else(|| look('x', extension))
        .unwrap_or_else(|| {
            Some(match file {
                f if f.ends_with(".html") => "html",
                f if f.ends_with(".ts") => "typescript",
                f if f.ends_with(".js") => "javascript",
                _ => "file",
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `getIconForFilePath` and `getIconForDirectoryPath`'s own answers, taken
    /// from the package by `scripts/icons.mjs`.
    const ANSWERS: &str = include_str!("../fixtures/file-icons.txt");

    #[test]
    fn answers_as_the_package_does() {
        let mut seen = 0;
        for line in ANSWERS.lines() {
            let [kind, path, want] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}")
            };
            let want = (want != "-").then_some(want);
            assert_eq!(name_of(path, kind == "d"), want, "{kind} {path}");
            seen += 1;
        }
        assert!(seen > 40, "{seen}");
    }

    #[test]
    fn every_glyph_is_a_picture_too() {
        for (line, dir) in NAMES.lines().map(|l| (&l[1..], l.starts_with('d'))) {
            let path = line.split('\t').next().unwrap();
            let (w, h) = file_pixels(path, dir).unwrap_or_else(|| panic!("{path}")).size();
            assert_eq!(w.max(h), 64, "{path}");
        }
    }

    #[test]
    fn every_name_has_a_drawing_in_colour() {
        for name in names()
            .values()
            .chain(&["file", "folder", "html", "typescript", "javascript"])
        {
            let glyph = glyphs().get(name).unwrap_or_else(|| panic!("no {name}"));
            assert!(glyph.view_box().is_some(), "{name}");
            assert!(
                ["fill=\"#", "stroke=\"#", "stop-color=\"#"]
                    .iter()
                    .any(|c| glyph.body.contains(c)),
                "{name} would be drawn as a silhouette"
            );
        }
    }
}
