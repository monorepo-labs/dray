//! What each setting looks like, there and here. The names are the same. There a
//! value is text: JSON, or for a few the words themselves. Here it is the value.

use serde::Deserialize;
use serde_json::{Map, Value};
use ui_base::dray_core::models::Effort;
use ui_base::store::split::Split;
use ui_theme::{Mode, Palette};

/// The setting `key` as this app keeps it, or `None` for one it has no use for
/// and for a value that says nothing here.
pub fn read(key: &str, text: &str) -> Option<Value> {
    if is_words(key) {
        return words(key, text).then(|| text.into());
    }
    let value: Value = serde_json::from_str(text).ok()?;
    if value.is_null() {
        return None;
    }
    shaped(key, value)
}

/// Written there with `setItem` and no `JSON.stringify`, so `1` is a word and
/// `useDays` is text that holds JSON. This app keeps both that way too.
fn is_words(key: &str) -> bool {
    let named = [
        "ade.mode",
        "ade.theme",
        "dray.addServerOrg",
        "dray.cloudPageOrg",
        "dray.lastSignInMethod",
        "dray.onboarded",
        "dray.onboardingBot",
        "dray.signInRequired",
        "dray.signInSkipped",
        "dray.signedIn",
        "dray.taskPrMerged",
        "dray.useDays",
    ];
    named.contains(&key) || key.starts_with("dray.cloudOrg.")
}

fn words(key: &str, text: &str) -> bool {
    match key {
        "ade.theme" => Palette::ALL.iter().any(|p| p.id() == text),
        "ade.mode" => Mode::ALL.iter().any(|m| m.id() == text),
        "dray.lastSignInMethod" => ["github", "google", "email"].contains(&text),
        "dray.useDays" => {
            let days: Value = serde_json::from_str(text).unwrap_or_default();
            days["n"].is_u64() && days["last"].is_string()
        }
        "dray.addServerOrg" | "dray.cloudPageOrg" => !text.is_empty(),
        key if key.starts_with("dray.cloudOrg.") => !text.is_empty(),
        _ => text == "1",
    }
}

fn shaped(key: &str, value: Value) -> Option<Value> {
    match key {
        "ade.autoHidePanelInBrowser"
        | "ade.autoUpdateAgents"
        | "ade.filesListShown"
        | "ade.islandEnabled"
        | "ade.issueTrackerCarried"
        | "ade.sidebarCollapsed"
        | "ade.splitLearned"
        | "dray.autoMergeHintHidden"
        | "dray.cloudSetup.ghSkipped"
        | "dray.holidayMode" => value.is_boolean().then_some(value),

        "ade.zoom" => value
            .as_f64()
            .is_some_and(|z| (0.5..=3.0).contains(&z))
            .then_some(value),
        "ade.filesListWidth" | "ade.rightPanelWidth" | "ade.sidebarWidth" => width(value),
        key if key.starts_with("ade.rightPanelWidth.") => width(value),

        "ade.diffStyle" => one_of(value, &["split", "unified"]),
        "ade.filesListSide" | "ade.panelSide" => one_of(value, &["left", "right"]),
        "ade.islandKey" => one_of(value, &["control", "option", "command"]),
        "ade.mentionKind" => one_of(value, &["issues", "prs"]),
        "ade.pullsPeople" => one_of(value, &["all", "involving", "mine", "review"]),
        "ade.pullsScope" => one_of(value, &["space", "all"]),
        // Stable is what no word at all means there. Here it would hand a reader who
        // installed a beta of this app by hand straight back to that one.
        "ade.updateChannel" => one_of(value, &["beta"]),
        "dray.prStartMode" => one_of(value, &["bot", "task"]),

        "ade.changelogSeen" | "ade.codeTheme" | "ade.issueRepo" | "ade.issueTracker" | "ade.openFileWith"
        | "ade.openWith" | "ade.projectFilter" | "ade.pullsOwner" | "ade.pullsRepo" | "ade.runInTerminal"
        | "ade.space" | "dray.boatServer" | "dray.cloudSize" | "dray.issueSendBot" | "dray.prStartBot" => {
            word(&value).then_some(value)
        }
        key if key.starts_with("dray.sandboxServer.") => word(&value).then_some(value),

        "ade.disabledAgents"
        | "ade.dismissedStalls"
        | "ade.fxStarsSeeded"
        | "ade.nudgedStalls"
        | "ade.projectOrder"
        | "ade.recentCommands"
        | "ade.spaces"
        | "ade.starredModels"
        | "dray.boatPicks"
        | "dray.cloudPicks" => rows(value, word),

        // Read whole there and here, so one odd row must not cost the rest.
        "ade.browserDevices" => rows(value, |row| {
            has_words(row, &["id", "label"]) && ["width", "height"].iter().all(|side| row[side].as_u64().is_some())
        }),
        "ade.boatHeld" => some(rows(value, |row| {
            has_words(row, &["id", "message"]) && (row["key"].is_null() || word(&row["key"]))
        })),
        "dray.botMoves" => some(rows(value, |row| {
            has_words(row, &["id", "bot", "from", "to"]) && (row["chat"].is_null() || word(&row["chat"]))
        })),
        "ade.handoff" => rows(value, Value::is_object),
        "ade.splitGroups" => rows(value, |row| Split::deserialize(row).is_ok()),

        "ade.offeredModels" | "ade.starredModelsByHarness" => {
            let lists = fields(value, |list| {
                list.as_array().is_some_and(|list| list.iter().all(Value::is_string))
            })?;
            Some(lists.into())
        }
        "ade.fxModelPick" | "ade.botMentionRepo" | "ade.newIssuePlace" | "dray.sandboxPicks" => {
            Some(fields(value, word)?.into())
        }
        "ade.fixAsks" => {
            let asks = fields(value, |ask| {
                has_words(ask, &["status"]) && ask["pr"].is_u64() && ask["at"].is_i64()
            })?;
            Some(asks.into())
        }
        // `null` is a server linked to no org.
        "dray.serverOrgs" => Some(fields(value, |org| org.is_null() || org.is_object())?.into()),
        "ade.openFiles" | "dray.cloudSignIns" => Some(fields(value, Value::is_object)?.into()),
        "ade.composerPrefs" => composer(value),

        // Read field by field here, as there. An unbound shortcut is a `null`.
        "ade.boat" | "ade.breakReminder" | "ade.digitChords" | "ade.shortcuts" => value.is_object().then_some(value),
        _ => None,
    }
}

/// The new task composer's picks. Its efforts are read whole, so one that is
/// gone must not cost the others.
fn composer(value: Value) -> Option<Value> {
    let Value::Object(mut picks) = value else { return None };
    if let Some(efforts) = picks.remove("effortByModel") {
        let known = |effort: &Value| serde_json::from_value::<Effort>(effort.clone()).is_ok();
        picks.extend(fields(efforts, known).map(|efforts| ("effortByModel".to_string(), efforts.into())));
    }
    Some(picks.into())
}

fn width(value: Value) -> Option<Value> {
    value.as_f64().is_some_and(|w| w > 0.0).then_some(value)
}

fn one_of(value: Value, known: &[&str]) -> Option<Value> {
    value.as_str().is_some_and(|v| known.contains(&v)).then_some(value)
}

fn word(value: &Value) -> bool {
    value.as_str().is_some_and(|v| !v.is_empty())
}

fn has_words(row: &Value, names: &[&str]) -> bool {
    names.iter().all(|name| word(&row[name]))
}

fn rows(value: Value, fits: impl Fn(&Value) -> bool) -> Option<Value> {
    let Value::Array(mut rows) = value else { return None };
    rows.retain(fits);
    Some(rows.into())
}

/// Work in hand: an empty list is none.
fn some(rows: Option<Value>) -> Option<Value> {
    rows.filter(|rows| *rows != Value::Array(Vec::new()))
}

fn fields(value: Value, fits: impl Fn(&Value) -> bool) -> Option<Map<String, Value>> {
    let Value::Object(mut fields) = value else { return None };
    fields.retain(|_, field| fits(field));
    Some(fields)
}
