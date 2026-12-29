//! What the New issue form holds, and what each tracker needs of it (`lib/newIssue.ts`).

use ui_base::dray_core::issues::{IssuePriority, IssueTracker};
use ui_base::{App, Prefs, json};
use ui_issues::{IssueFilters, IssueGroup, IssueUnavailable, NewIssue, Plugins, open_or_closed, tracker_id};

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub tracker: IssueTracker,
    /// The group it goes in, by the tracker's own id for one.
    pub place: Option<String>,
    pub title: String,
    pub body: String,
    pub kind: Option<String>,
    pub priority: IssuePriority,
    pub labels: Vec<String>,
}

impl Draft {
    pub fn blank(prefs: &Prefs, tracker: IssueTracker, place: Option<String>) -> Draft {
        Draft {
            tracker,
            place: place.or_else(|| read_place(prefs, tracker)),
            title: String::new(),
            body: String::new(),
            kind: None,
            priority: IssuePriority::None,
            labels: Vec::new(),
        }
    }

    pub fn written(&self) -> bool {
        !self.title.trim().is_empty() || !self.body.trim().is_empty()
    }
}

const PLACES_KEY: &str = "ade.newIssuePlace";

/// Where the last issue filed on `tracker` went, which the next one starts on.
fn read_place(prefs: &Prefs, tracker: IssueTracker) -> Option<String> {
    prefs
        .get(PLACES_KEY)?
        .get(tracker_id(tracker))?
        .as_str()
        .map(str::to_string)
}

pub fn remember_place(app: &mut App, tracker: IssueTracker, place: &str) {
    let mut places = app
        .prefs
        .get(PLACES_KEY)
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or(json!({}));
    places[tracker_id(tracker)] = place.into();
    app.prefs.set(PLACES_KEY, places);
}

/// What `tracker` files an issue under, and what to call one.
pub fn places_of(tracker: IssueTracker, filters: Option<&IssueFilters>) -> (&'static str, &[IssueGroup]) {
    let teams = filters.map_or(&[][..], |f| &f.teams);
    match tracker {
        IssueTracker::Linear => ("team", teams),
        IssueTracker::Github => ("repository", teams),
        IssueTracker::Gitlab => ("project", teams),
        IssueTracker::Plugin(_) => ("project", filters.map_or(&[][..], |f| &f.projects)),
    }
}

/// Where a draft goes: its own pick, else the only place there is.
pub fn place_for(draft: &Draft, places: &[IssueGroup]) -> Option<String> {
    let picked = places.iter().find(|p| Some(&p.id) == draft.place.as_ref());
    let only = places.first().filter(|_| places.len() == 1);
    picked.or(only).map(|p| p.id.clone())
}

/// The draft as `create_issue` takes it.
pub fn to_new_issue(draft: &Draft, place: Option<&str>) -> NewIssue {
    let in_team = draft.tracker == IssueTracker::Linear || open_or_closed(draft.tracker);
    let named = |on: bool| place.filter(|_| on).map(str::to_string);
    NewIssue {
        title: draft.title.trim().into(),
        body: Some(draft.body.trim().to_string()).filter(|b| !b.is_empty()),
        team: named(in_team),
        project: named(!in_team),
        kind: draft.kind.clone(),
        priority: priority_id(draft.priority).map(str::to_string),
        labels: draft.labels.clone(),
    }
}

/// A priority as the server spells it, or `None` for none.
fn priority_id(priority: IssuePriority) -> Option<&'static str> {
    match priority {
        IssuePriority::Urgent => Some("urgent"),
        IssuePriority::High => Some("high"),
        IssuePriority::Medium => Some("medium"),
        IssuePriority::Low => Some("low"),
        IssuePriority::None => None,
    }
}

/// Dray's own connection going down with a call still out, in the words of
/// servers.rs, transport.ts and `ui-wire`. "is not connected" is one that never went.
fn dropped(detail: &str) -> bool {
    let named = detail.strip_prefix("lost the connection to ");
    named.is_some_and(|server| !server.is_empty())
        || detail == "the connection closed before the server answered"
        || detail == "connection to dray-serve closed"
}

/// A write no answer came back for may have landed, so sending it again can make a second one.
pub fn unanswered(plugins: &Plugins, error: &IssueUnavailable, tracker: IssueTracker, verb: &str) -> Option<String> {
    let name = plugins.name(tracker);
    match error {
        IssueUnavailable::Other(detail) if dropped(detail) => Some(format!(
            "No answer came back, so this may have been {verb}. Look in {name} before you try again."
        )),
        IssueUnavailable::Offline(_) => Some(format!(
            "{name} didn't answer, so this may have been {verb}. Look there before you try again."
        )),
        _ => None,
    }
}

/// Where the reader can finish an issue Dray couldn't file. `held` is any
/// issue's address there, the one way to know a plugin's site.
pub fn tracker_page(tracker: IssueTracker, place: Option<&str>, held: Option<&str>) -> Option<String> {
    match tracker {
        IssueTracker::Github => Some(match place {
            Some(place) => format!("https://github.com/{place}/issues/new"),
            None => "https://github.com".into(),
        }),
        IssueTracker::Linear => Some("https://linear.app".into()),
        _ => held.and_then(origin),
    }
}

fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())?;
    Some(format!("{scheme}://{host}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JIRA: IssueTracker = IssueTracker::Plugin("jira");

    fn draft() -> Draft {
        Draft {
            tracker: JIRA,
            place: Some("WEB".into()),
            title: " Fix it ".into(),
            body: " ".into(),
            kind: Some("Bug".into()),
            priority: IssuePriority::None,
            labels: vec!["ui".into()],
        }
    }

    fn group(id: &str, name: &str) -> IssueGroup {
        IssueGroup {
            id: id.into(),
            name: name.into(),
        }
    }

    fn web() -> IssueGroup {
        group("WEB", "Website")
    }

    fn app() -> IssueGroup {
        group("APP", "App")
    }

    fn other(detail: &str) -> IssueUnavailable {
        IssueUnavailable::Other(detail.into())
    }

    #[test]
    fn goes_in_a_team_a_repository_or_a_plugins_project() {
        let made = json!(to_new_issue(&draft(), Some("WEB")));
        let want = json!({
            "title": "Fix it", "body": null, "team": null, "project": "WEB",
            "type": "Bug", "priority": null, "labels": ["ui"],
        });
        assert_eq!(made, want);

        let on_github = Draft {
            tracker: IssueTracker::Github,
            priority: IssuePriority::High,
            ..draft()
        };
        let made = json!(to_new_issue(&on_github, Some("acme/web")));
        assert_eq!(
            (&made["team"], &made["project"], &made["priority"]),
            (&json!("acme/web"), &json!(null), &json!("high"))
        );

        let filters = IssueFilters {
            teams: vec![app()],
            projects: vec![web()],
            ..IssueFilters::default()
        };
        assert_eq!(places_of(JIRA, Some(&filters)), ("project", &[web()][..]));
        assert_eq!(
            places_of(IssueTracker::Github, Some(&filters)),
            ("repository", &[app()][..])
        );
        assert_eq!(places_of(IssueTracker::Linear, None), ("team", &[][..]));
    }

    #[test]
    fn asks_where_only_while_there_is_a_choice() {
        let placed = |place: Option<&str>| Draft {
            place: place.map(str::to_string),
            ..draft()
        };
        assert_eq!(place_for(&draft(), &[web(), app()]).as_deref(), Some("WEB"));
        assert_eq!(place_for(&placed(Some("GONE")), &[web(), app()]), None);
        assert_eq!(place_for(&placed(None), &[app()]).as_deref(), Some("APP"));
    }

    #[test]
    fn warns_of_a_second_one_only_where_no_answer_came() {
        let plugins = Plugins::default();
        let said = |e| unanswered(&plugins, &e, IssueTracker::Github, "created");
        assert_eq!(
            said(IssueUnavailable::Offline(String::new())).as_deref(),
            Some("GitHub didn't answer, so this may have been created. Look there before you try again.")
        );
        assert_eq!(said(other("no")), None);
    }

    #[test]
    fn warns_of_one_where_drays_own_connection_went_down_with_it() {
        let plugins = Plugins::default();
        let said = |detail| unanswered(&plugins, &other(detail), IssueTracker::Github, "posted");
        for detail in [
            "lost the connection to box",
            "the connection closed before the server answered",
            "connection to dray-serve closed",
        ] {
            assert_eq!(
                said(detail).as_deref(),
                Some("No answer came back, so this may have been posted. Look in GitHub before you try again.")
            );
        }
        // Never sent.
        assert_eq!(said("box is not connected"), None);
    }

    #[test]
    fn knows_where_to_finish_by_hand() {
        let page = tracker_page(IssueTracker::Github, Some("acme/web"), None);
        assert_eq!(page.as_deref(), Some("https://github.com/acme/web/issues/new"));
        let page = tracker_page(JIRA, None, Some("https://acme.example/browse/WEB-1"));
        assert_eq!(page.as_deref(), Some("https://acme.example"));
        assert_eq!(tracker_page(JIRA, None, None), None);
    }
}
