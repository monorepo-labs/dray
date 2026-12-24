//! Issues posted by `dray session issue-card`, each on a tile of its own. A row
//! opens its issue in the chat's side panel; the play button hands it to the
//! agent to work on (`components/chat/IssueCard.tsx`).

use rune::{Color, Cursor, El, Tx, col, el, icon, row, text};
use ui_base::dray_core::events::IssueCardRow;
use ui_base::dray_core::issues::{IssueLabel, IssueRef, IssueTracker};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{self, Button, Size, Variant};
use ui_base::theme::Theme;
use ui_base::{Action, App, error_text, fade, json, mix, radius, type_};

use crate::card::facts;
use crate::merge_card::{open_link, surface};
use crate::{State, Visit, state, visit};

/// One issue on its way to the agent.
pub enum Start {
    Sending,
    Failed(String),
}

pub fn draw(
    app: &App,
    session: &str,
    card: &str,
    repo: &str,
    tracker_name: Option<&str>,
    issues: &[IssueCardRow],
) -> El {
    let look = app.look();
    let c = &look.c;
    // A settled chat has no agent to tell.
    let settled = app.store.session(session).is_none_or(|i| i.archived);
    let facts = facts(app, session);
    let started = facts.starts.get(card);
    let header = row()
        .px(10.0)
        .pt(6.0)
        .pb(4.0)
        .gap(6.0)
        .items_center()
        .child(tracker_icon(look, repo, issues))
        .child(
            text(tracker_name.unwrap_or(repo).to_string())
                .font(type_::XS)
                .color(c.muted_foreground)
                .truncate()
                .shrink(),
        );
    let tiles = issues.iter().map(|issue| {
        let action = if issue.closed {
            None
        } else if started.is_some_and(|s| s.contains(&issue.number)) {
            Some(started_mark(look))
        } else {
            (!settled).then(|| work_on(app, session, card, issue))
        };
        tile(app, session, card, repo, issue, action)
    });
    let edge = if look.dark { 0.5 } else { 0.0 };
    let mut e = col()
        .key(format!("issue-card/{card}"))
        .padding(4.0 + edge)
        .child(header)
        .child(col().w_full().gap(2.0).children(tiles));
    if look.dark {
        e = e.border(0.5, fade(c.border, 0.5));
    }
    surface(look, e)
}

/// A plugin's card names its tracker where a repository goes. Its own mark is
/// the `issue-data` part's to load; without one it is a letter, as in React.
fn tracker_icon(look: &Theme, repo: &str, issues: &[IssueCardRow]) -> El {
    let ink = look.c.muted_foreground;
    if issues.first().is_some_and(|i| i.identifier.is_some()) {
        let letter: String = repo.chars().take(1).flat_map(char::to_uppercase).collect();
        let mark = text(letter).font(type_::medium(type_::XS)).color(ink);
        return row().size(12.0, 12.0).center().child(mark).a11y_hidden();
    }
    let mark = match IssueTracker::of(&format!("{repo}#1")) {
        IssueTracker::Gitlab => &dray::GIT_LAB,
        _ => &dray::GIT_HUB,
    };
    icon(mark, 12.0).color(ink)
}

/// `owner/repo#n`, or a plugin's own address.
fn row_ref(repo: &str, issue: &IssueCardRow) -> IssueRef {
    let identifier = issue
        .identifier
        .clone()
        .unwrap_or_else(|| format!("{repo}#{}", issue.number));
    IssueRef {
        tracker: IssueTracker::of(&identifier),
        id: String::new(),
        identifier,
        title: issue.title.clone(),
        url: issue.url.clone(),
    }
}

/// `#n`, or a plugin's key without its tracker: `WEB-12` of `jira:WEB-12`.
fn name(issue: &IssueCardRow) -> String {
    let Some(address) = &issue.identifier else {
        return format!("#{}", issue.number);
    };
    match IssueTracker::of(address) {
        IssueTracker::Plugin(id) => address[id.len() + 1..].into(),
        _ => address.rfind('#').map_or(address.as_str(), |at| &address[at..]).into(),
    }
}

/// One issue on a fill of its own. A closed one's number turns purple.
fn tile(app: &App, session: &str, card: &str, repo: &str, issue: &IssueCardRow, action: Option<El>) -> El {
    let look = app.look();
    let c = &look.c;
    // GitHub's own closed purple: its light one is too deep to read on dark.
    let closed = Color::srgb(if look.dark { 0xa371f7 } else { 0x8250df });
    let state = if issue.closed { "closed" } else { "open" };
    let number = text(name(issue))
        .font(type_::UI)
        .font_features([(*b"tnum", 1)])
        .color(if issue.closed { closed } else { c.muted_foreground })
        .label(format!("{}, {state}", name(issue)));
    let title = text(issue.title.clone())
        .font(type_::UI)
        .color(if issue.closed { c.muted_foreground } else { c.foreground })
        .truncate()
        .grow(1.0)
        .min_w(0.0);
    let (of, at) = (row_ref(repo, issue), session.to_string());
    let open = row()
        .key(format!("issue/{card}/{}", issue.number))
        .role("button")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .child(number)
        .child(title)
        .children(label_dots(look, &issue.labels))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            open(app, &at, &of, tx);
        });
    // One width for the button, Started and nothing, so the rows line up.
    let slot = row().w(80.0).pr(4.0).justify_end().children(action);
    row()
        .w_full()
        .gap(4.0)
        .items_center()
        .radius(radius::LG)
        .fill(mix(c.muted, 0.55, Color::TRANSPARENT))
        .hover_fill(look.fill_soft())
        .child(kit::focus_ring(look, open))
        .child(slot)
}

/// In the side panel of its chat; in the browser on ⌘-click.
fn open(app: &mut App, session: &str, issue: &IssueRef, tx: &mut Tx) {
    if tx.mods().cmd {
        return open_link(app, &issue.url, tx);
    }
    let (session, issue) = (session.into(), issue.clone());
    app.act(Action::PickIssue { session, issue }, tx);
}

fn label_dots(look: &Theme, labels: &[IssueLabel]) -> Option<El> {
    if labels.is_empty() {
        return None;
    }
    let dots = labels.iter().take(4).map(|label| {
        let ink = hex(&label.color).map_or(look.c.muted_foreground, |rgb| {
            let [r, g, b] = if look.dark { rgb } else { readable(rgb) };
            Color::srgb(u32::from_be_bytes([0, r, g, b]))
        });
        el().size(8.0, 8.0).radius(4.0).fill(ink)
    });
    let names: Vec<_> = labels.iter().map(|l| l.name.as_str()).collect();
    Some(row().gap(2.0).items_center().children(dots).help(names.join(", ")))
}

fn started_mark(look: &Theme) -> El {
    let c = &look.c;
    row()
        .px(6.0)
        .gap(4.0)
        .items_center()
        .child(icon(&lucide::CHECK, 14.0).color(c.accent_add))
        .child(text("Started").font(type_::XS).color(c.muted_foreground))
}

/// The play button: hands the issue to the agent, whose log then says Started.
fn work_on(app: &App, session: &str, card: &str, issue: &IssueCardRow) -> El {
    let look = app.look();
    let c = &look.c;
    let of = (visit(app, card), issue.number);
    let start = state(app).starts.get(&of);
    let key = format!("issue/{card}/{}/start", issue.number);
    let help = match start {
        Some(Start::Failed(why)) => format!("Couldn't start: {why}"),
        _ => "Work on it".into(),
    };
    let mut e = Button::new(key)
        .name(format!("Work on {}", name(issue)))
        .variant(Variant::Ghost)
        .size(Size::IconSm);
    e = match start {
        Some(Start::Sending) => e.trailing(kit::spinner(14.0, c.muted_foreground)).disabled(true),
        Some(Start::Failed(_)) => e.trailing(icon(&lucide::PLAY, 14.0).color(c.destructive).group_color(c.foreground)),
        None => e.icon(&lucide::PLAY).icon_size(14.0).muted(),
    };
    let session = session.to_string();
    e.build(look)
        .help(help)
        .on_press(move |app: &mut App| approve(app, &session, of.clone()))
}

fn approve(app: &mut App, session: &str, of: (Visit, u64)) {
    let args = json!({ "sessionId": session, "cardId": of.0.1, "number": of.1 });
    let starts = &mut app.part_mut::<State>().starts;
    starts.retain(|((visit, _), _), _| *visit == of.0.0);
    starts.insert(of.clone(), Start::Sending);
    app.call("approve_issue", args, move |app, reply, _| {
        let starts = &mut app.part_mut::<State>().starts;
        match reply {
            // The logged hand-off has landed by now, so Started takes over.
            Ok(_) => drop(starts.remove(&of)),
            Err(e) => {
                if let Some(start) = starts.get_mut(&of) {
                    *start = Start::Failed(error_text(&e));
                }
            }
        }
    });
}

/// The most luminous a mark may be on light: WCAG's 3:1 against white.
const MAX_LUMINANCE: f32 = 0.3;

fn hex(color: &str) -> Option<[u8; 3]> {
    let digits = color.trim().strip_prefix('#').filter(|d| d.len() == 6)?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn luminance(rgb: [u8; 3]) -> f32 {
    let [r, g, b] = rgb.map(|c| rune::color::srgb_decode(f32::from(c) / 255.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// A tracker's colour, dark enough to read on light: the hue is kept and the
/// lightness spent (`lib/issueColor.ts`). Measured again after each pass, since
/// one falls short by a hair on Linear's own yellow.
fn readable(rgb: [u8; 3]) -> [u8; 3] {
    let (mut scale, mut out) = (1.0, rgb);
    for _ in 0..8 {
        let l = luminance(out);
        if l <= MAX_LUMINANCE {
            break;
        }
        scale *= (MAX_LUMINANCE / l).powf(1.0 / 2.4);
        out = rgb.map(|c| (f32::from(c) * scale).round() as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(number: u64, identifier: Option<&str>) -> IssueCardRow {
        let row = json!({ "number": number, "title": format!("Issue {number}"), "url": format!("u{number}"), "identifier": identifier });
        serde_json::from_value(row).expect("a row")
    }

    #[test]
    fn a_row_opens_by_owner_repo_and_number() {
        assert_eq!(row_ref("acme/app", &issue(4, None)).identifier, "acme/app#4");
        let gitlab = row_ref("acme/platform/api", &issue(57, None));
        assert_eq!(gitlab.tracker, IssueTracker::Gitlab);
    }

    #[test]
    fn a_row_opens_in_the_chats_panel_not_the_issues_page() {
        let mut app = App::bare();
        app.open("s");
        open(&mut app, "s", &row_ref("acme/app", &issue(4, None)), &mut Tx::default());
        assert_eq!(app.nav.panel, Some(ui_base::PanelTab::Issue));
        assert_eq!(app.nav.page, ui_base::Page::Task);
    }

    #[test]
    fn a_failed_start_stands_until_the_chat_is_left() {
        let mut app = App::with_parts(&[&crate::BotCards]);
        app.open("s");
        let of = (visit(&app, "e0"), 4);
        approve(&mut app, "s", of.clone());
        assert!(matches!(state(&app).starts[&of], Start::Failed(_)));
        app.open("t");
        app.open("s");
        assert!(!state(&app).starts.contains_key(&(visit(&app, "e0"), 4)));
    }

    #[test]
    fn a_plugins_row_opens_by_its_own_address_and_reads_as_its_key() {
        let jira = issue(1, Some("jira:WEB-12"));
        let opened = row_ref("jira", &jira);
        assert_eq!(opened.identifier, "jira:WEB-12");
        assert!(matches!(opened.tracker, IssueTracker::Plugin("jira")));
        assert_eq!(name(&jira), "WEB-12");
        assert_eq!(name(&issue(4, None)), "#4");
    }

    #[test]
    fn a_pale_label_is_darkened_until_it_reads_on_light_and_keeps_its_hue() {
        for pale in ["#ffffff", "#f2c94c", "#a2eeef", "#ededed"] {
            let rgb = hex(pale).expect("a colour");
            assert!(luminance(readable(rgb)) <= MAX_LUMINANCE, "{pale}");
        }
        let deep = hex("#5319e7").expect("a colour");
        assert_eq!(readable(deep), deep);
        let [r, g, b] = readable(hex("#f2c94c").expect("a colour"));
        assert!(r > g && g > b);
        assert_eq!(hex("red"), None);
    }
}
