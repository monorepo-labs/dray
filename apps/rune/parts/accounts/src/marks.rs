//! `AgentIcon.tsx` on the text's own colour, the only way this tab draws it, and
//! the registry's icons fetched off the web.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use rune::{Color, El, el};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::AgentIcon;
use ui_base::kit::Look;
use ui_base::{App, fade};

/// The colour of a section's heading, for a mark that stands in it.
pub fn in_heading(look: &Look, dim: bool) -> Color {
    fade(look.c.muted_foreground, if dim { 0.6 } else { 1.0 })
}

/// An agent's mark. `acp` is an added agent's name and registry icon.
pub fn agent(harness: &str, acp: Option<(&str, Option<&str>)>, size: f32, ink: Color) -> El {
    let harness = Harness::from_wire_name(harness).unwrap_or(Harness::ClaudeCode);
    match (harness, acp) {
        // An added agent's mark keeps its own size, being no `svg` in React.
        (Harness::Acp(_), Some((label, url))) => registry(label, url, ink),
        (Harness::Acp(id), None) => registry(id, None, ink),
        _ => AgentIcon::new(harness).el(size, ink),
    }
}

/// A registry agent's icon in the text's colour, or its first letter on a tile.
pub fn registry(label: &str, url: Option<&str>, ink: Color) -> El {
    let draw = |url: Option<&str>| AgentIcon::new(Harness::Acp("")).added(Some(label), url).el(16.0, ink);
    let Some(address) = url.filter(|url| on_the_web(url)) else {
        return draw(url);
    };
    FETCHED.with_borrow(|here| match here.get(address) {
        Some(icon) => draw(Some(icon)),
        // Not here yet, or lost on the way: a mask with no picture draws nothing.
        None => el().size(16.0, 16.0).role("img").label(label),
    })
}

/// As much as the core takes of an icon it inlines.
const MOST: usize = 64 * 1024;

thread_local! {
    /// What the web answered, by address, as the `data:` URL the core would
    /// have inlined it as once added.
    static FETCHED: RefCell<HashMap<String, String>> = RefCell::default();
}

/// The registry names its icons by web address.
fn on_the_web(url: &str) -> bool {
    url.starts_with("https://")
}

/// Keeps an icon that can be drawn. One that can't isn't here, so it is asked for
/// again.
fn land(address: String, icon: String) {
    if ui_base::icons::art(&icon).is_some() {
        FETCHED.with_borrow_mut(|here| here.insert(address, icon));
    }
}

/// Fetches the icons at `urls` that are not here yet, all at once. One the
/// network lost is asked for again when the registry is next read.
pub fn fetch<'a>(app: &App, urls: impl Iterator<Item = &'a str>) {
    let Some(handle) = app.handle() else { return };
    let here = |url: &str| FETCHED.with_borrow(|here| here.contains_key(url));
    let wanted: Vec<String> = urls.filter(|u| on_the_web(u) && !here(u)).map(String::from).collect();
    if wanted.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(e) => return log::warn!("no registry icons: {e}"),
        };
        runtime.block_on(async {
            let mut out = tokio::task::JoinSet::new();
            for url in wanted {
                out.spawn(async move { (inlined(&url).await, url) });
            }
            while let Some(Ok((icon, url))) = out.join_next().await {
                if let Some(icon) = icon {
                    handle.update(move |_, _| land(url, icon));
                }
            }
        });
    });
}

/// The icon at `url` as a `data:` URL (`inline_icon` in the core's `registry.rs`).
async fn inlined(url: &str) -> Option<String> {
    let asked = dray_core::http().get(url).timeout(Duration::from_secs(10)).send();
    let reply = asked.await.ok().filter(|r| r.status().is_success())?;
    let kind = reply.headers().get("content-type").and_then(|v| v.to_str().ok());
    let kind = kind.map_or("image/svg+xml", |v| v.split(';').next().unwrap_or(v).trim());
    let kind = Some(kind).filter(|k| k.starts_with("image/"))?.to_string();
    let bytes = reply.bytes().await.ok().filter(|b| b.len() <= MOST)?;
    let body = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{kind};base64,{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(address: &str) -> bool {
        FETCHED.with_borrow(|here| here.contains_key(address))
    }

    #[test]
    fn an_icon_off_the_web_is_held_once_it_lands() {
        let (address, icon) = (
            "https://example.com/a.svg",
            "<svg viewBox='0 0 16 16'><path d='M2 2h12v12H2Z'/></svg>",
        );
        assert!(!held(address));
        land(address.into(), format!("data:image/svg+xml,{icon}"));
        assert!(held(address));
    }

    #[test]
    fn a_page_in_an_icons_place_is_asked_for_again() {
        land(
            "https://example.com/b.svg".into(),
            "data:image/svg+xml,<html>busy</html>".into(),
        );
        assert!(!held("https://example.com/b.svg"));
    }
}
