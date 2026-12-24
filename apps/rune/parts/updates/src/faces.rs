//! Art the app draws live in place of the still the website shows
//! (`BotFacesArt.tsx`).

use rune::{El, row};
use ui_base::App;
use ui_base::faces::{Avatar, Mood, bot_face};

const BOTS: [(&str, f32, &str, Mood); 3] = [
    ("round", 250.0, "blue", Mood::Working),
    ("cloud", 340.0, "pink", Mood::Alive(0.0)),
    ("brain", 50.0, "orange", Mood::Alive(0.0)),
];

/// Whether the highlight's picture is one the app draws itself, by the still's
/// file name: `changelog/bot-faces.png` on the site, `bot-faces-white.png` in a demo.
pub fn is_live(url: &str) -> bool {
    // A query or a hash would otherwise hide the extension.
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let file = path.rsplit('/').next().unwrap_or_default();
    let name = match file.rsplit_once('.') {
        Some((name, ext)) if !ext.is_empty() => name.strip_suffix("-white").unwrap_or(name),
        _ => file,
    };
    name == "bot-faces"
}

/// Three faces straight on white, the first working: 29% of the width each,
/// midway between the card's title and its foot.
pub fn view(app: &App, alt: &str, width: f32) -> El {
    let faces = BOTS.map(|(shape, hue, colour, mood)| {
        let avatar = Avatar {
            shape: shape.into(),
            hue,
            colour: Some(colour.into()),
        };
        bot_face(app.look(), &avatar, width * 0.29, mood)
    });
    let art = row()
        .w(width)
        .h(width * 9.0 / 16.0)
        .fill(rune::Color::WHITE)
        .items_start()
        .justify_between()
        .px(width * 0.0435)
        .pt(width * 0.1145)
        .children(faces);
    match alt {
        "" => art,
        alt => art.role("img").label(alt),
    }
}

#[cfg(test)]
mod tests {
    use super::is_live;

    #[test]
    fn knows_the_still_by_its_name() {
        for url in [
            "https://www.drayhq.com/changelog/bot-faces.png",
            "/demo/whats-new/bot-faces-white.png?v=2",
            "bot-faces.webp#x",
        ] {
            assert!(is_live(url), "{url}");
        }
        for url in [
            "https://www.drayhq.com/changelog/faces.png",
            "https://www.drayhq.com/bot-faces/other.png",
            "",
        ] {
            assert!(!is_live(url), "{url}");
        }
    }
}
