//! What a reply shows beside its words, for a caller that draws that itself.

use rune::El;
use ui_base::store::place::{LOCAL, qualify, server_of};
use ui_base::{App, Shown};
use ui_text::borrowed::{MediaKind, media_kind};
use ui_text::file_path::absolute_path;

use crate::state::{Reading, admit};
use crate::tree::{Node, Paths, parse};

/// The pictures and recordings `source`, said in a chat working in `cwd`, shows,
/// in its order and each once. Those on disk are qualified for their server.
pub fn media(cwd: Option<&str>, source: &str) -> Vec<Shown> {
    let mut out = Vec::new();
    gather(&parse(source, Paths::Found, false), cwd, &mut out);
    out
}

fn gather(nodes: &[Node], cwd: Option<&str>, out: &mut Vec<Shown>) {
    let file = |path: &str| {
        let path = absolute_path(path, cwd)?;
        let video = media_kind(&path)? == MediaKind::Video;
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let src = qualify(&path, cwd.map_or(LOCAL, server_of));
        Some(Shown { src, name, video })
    };
    for node in nodes {
        let found = match node {
            Node::Path { path, .. } | Node::Picture { path, .. } => file(path),
            Node::Pictures(kids) => {
                gather(kids, cwd, out);
                None
            }
            Node::El(e) if e.tag == "img" => {
                let src = e.attr("src").filter(|src| src.starts_with("http"));
                src.map(|src| Shown {
                    src: src.into(),
                    name: e.attr("alt").filter(|alt| !alt.is_empty()).unwrap_or("image").into(),
                    video: false,
                })
            }
            Node::El(e) => {
                gather(&e.kids, cwd, out);
                None
            }
            Node::Text(_) => None,
        };
        out.extend(found.filter(|found| out.iter().all(|had| had.src != found.src)));
    }
}

/// Whether the file at `path` is known to be a recording, which
/// [`watch_video`] asks.
pub fn video(app: &App, path: &str) -> bool {
    app.part::<Reading>().is_some_and(|r| r.plays(path))
}

/// Has `e` ask, as it comes on screen, whether `path` is a recording.
pub fn watch_video(e: El, path: &str) -> El {
    let path = path.to_string();
    e.on_mount(move |app: &mut App, _: &mut rune::Tx| admit(app, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Vec<(String, bool)> {
        let all = media(Some("/work"), source);
        all.into_iter().map(|s| (s.src, s.video)).collect()
    }

    #[test]
    fn finds_what_a_reply_shows_in_its_order_and_once() {
        let source = "Done, see `shots/a.png`.\n\n![after](/tmp/b.png)\n\n/tmp/run.mp4 and again /tmp/b.png\n\n![](https://x.dev/c.png)";
        let want = [
            ("/work/shots/a.png", false),
            ("/tmp/b.png", false),
            ("/tmp/run.mp4", true),
            ("https://x.dev/c.png", false),
        ];
        assert_eq!(found(source), want.map(|(src, video)| (src.to_string(), video)));
        assert!(found("Changed src/main.rs.").is_empty());
    }
}
