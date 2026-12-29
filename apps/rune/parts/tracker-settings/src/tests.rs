use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use dray_core::byo_boat::plugin::Maker;
use dray_core::issues::IssueTracker;
use rune::{Key, KeyEvent, Mods, Runtime};
use ui_base::snapshot::WAITING;
use ui_base::{App, Part, Place, Reply, Value, json};
use ui_issues::{FINISHING_UPDATE, IntegrationsView, IssueData, TrackerPlugin, data, tracker_id, tracker_of_id};

use crate::market::*;
use crate::offers::Spot;
use crate::{TrackerSettings, connect, scene, state};

fn login(tracker: &str) -> Value {
    json!({ "tracker": tracker, "userId": "maya-k", "userName": "Maya", "orgName": "Acme" })
}

fn view(more: Value) -> IntegrationsView {
    let mut view = json!({ "linear": null, "github": null, "gitlab": null, "off": [], "on": [], "plugins": [] });
    view.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(view).unwrap()
}

fn listing(name: &str, kind: &str) -> Listing {
    Listing {
        name: name.into(),
        title: name.to_uppercase(),
        kind: kind.into(),
        ..Listing::default()
    }
}

/// `trackerOffers.test.ts`.
mod tracker_offers {
    use super::*;

    fn ids(offers: &[Offer]) -> Vec<&str> {
        offers.iter().map(|o| o.id.as_str()).collect()
    }

    #[test]
    fn leads_with_the_built_in_ones_saying_who_is_signed_in() {
        let view = view(json!({ "github": login("github"), "gitlabReading": true }));
        let (built_in, _) = offers(Some(&view), &[]);
        assert_eq!(ids(&built_in), ["github", "linear", "gitlab"]);
        assert_eq!(built_in[0].signed_in.as_deref(), Some("maya-k"));
        assert_eq!(built_in[1].signed_in, None);
        assert!(built_in[2].reading);
    }

    #[test]
    fn leaves_out_what_is_on_issues_and_puts_back_what_was_signed_out_since() {
        let on = view(json!({ "linear": login("linear"), "github": login("github"), "on": ["github"] }));
        assert_eq!(ids(&offers(Some(&on), &[]).0), ["gitlab"]);
        let out = view(json!({ "on": ["github"] }));
        assert!(ids(&offers(Some(&out), &[]).0).contains(&"github"));
    }

    #[test]
    fn offers_an_installed_plugin_before_the_listed_ones_once_each() {
        let view = view(json!({ "plugins": [
            { "id": "trello", "name": "Trello", "account": null },
            { "id": "jira", "name": "Jira", "account": login("jira") },
        ] }));
        let listed = [
            listing("asana", "issues"),
            listing("jira", "issues"),
            listing("trello", "issues"),
            listing("nimbus", "sandbox"),
        ];
        let (_, plugins) = offers(Some(&view), &listed);
        assert_eq!(ids(&plugins), ["trello", "asana"]);
        assert!(plugins[0].plugin.is_some() && plugins[0].listing.is_some());
        assert!(plugins[1].plugin.is_none());
    }

    #[test]
    fn says_who_made_one_by_its_own_install_never_a_listing_of_the_same_name() {
        let made = Maker {
            author: "ada".into(),
            source: None,
        };
        let listed = Listing {
            author: "someone".into(),
            ..listing("jira", "issues")
        };
        let own = TrackerPlugin {
            maker: Some(made.clone()),
            ..TrackerPlugin::default()
        };
        assert_eq!(plugin_maker(Some(&own), Some(&listed)), Some(made));
        assert_eq!(plugin_maker(Some(&TrackerPlugin::default()), Some(&listed)), None);
        assert_eq!(plugin_maker(None, Some(&listed)).unwrap().author, "someone");
        assert_eq!(plugin_maker(None, None), None);
    }
}

/// `pluginMarket.test.ts`.
mod plugin_market {
    use super::*;

    #[test]
    fn says_nothing_for_none_or_for_a_count_nobody_read() {
        assert_eq!([install_count(Some(0)), install_count(None)], [None, None]);
    }

    #[test]
    fn shortens_a_long_one() {
        // The rest are what `Intl.NumberFormat` answers.
        let cases = [
            (1, "1"),
            (640, "640"),
            (1240, "1.2K"),
            (999, "999"),
            (1000, "1K"),
            (9949, "9.9K"),
            (9950, "10K"),
            (10_500, "11K"),
            (999_499, "999K"),
            (999_500, "1M"),
            (1_234_567, "1.2M"),
        ];
        for (n, shown) in cases {
            assert_eq!(install_count(Some(n)).as_deref(), Some(shown));
        }
    }

    #[test]
    fn names_the_code_at_the_commit_installed() {
        let mut l = Listing {
            repo: "ada/plugins".into(),
            commit: "abc".into(),
            ..Listing::default()
        };
        assert_eq!(listing_source(&l), "https://github.com/ada/plugins/tree/abc");
        l.path = Some("jira".into());
        assert_eq!(listing_source(&l), "https://github.com/ada/plugins/tree/abc/jira");
    }
}

/// The part against a server that keeps what it is told, pressed as a reader would.
mod pressed {
    use super::*;

    #[derive(Default)]
    struct Server {
        view: Value,
        calls: Vec<(String, Value)>,
        /// A command to refuse, and in what words.
        refuses: HashMap<&'static str, &'static str>,
        /// A command it never answers.
        silent: Option<&'static str>,
    }

    type Held = Arc<Mutex<Server>>;

    fn plugin(id: &str, listed: Option<&str>) -> Value {
        json!({
            "id": id, "name": id, "listed": listed, "account": null,
            "fields": [
                { "id": "site", "label": "Site", "secret": false, "optional": false, "url": null },
                { "id": "token", "label": "Token", "secret": true, "optional": false, "url": "{site}/tokens" },
            ],
        })
    }

    fn answer(server: &Held, cmd: &str, args: &Value) -> Reply {
        let mut s = server.lock().unwrap();
        s.calls.push((cmd.into(), args.clone()));
        if s.silent == Some(cmd) {
            return WAITING;
        }
        if let Some(why) = s.refuses.get(cmd) {
            return Err(json!(why));
        }
        let id = args["id"].as_str().unwrap_or_default();
        match cmd {
            "plugin_listings" => {
                let listed = |name: &str| json!({ "name": name, "title": name, "kind": "issues", "author": "ada", "repo": "ada/x", "commit": "new", "installs": 3 });
                return Ok(json!(["jira", "asana", "b", "c", "d"].map(listed)));
            }
            "recheck_gh" => return Ok(json!(false)),
            "plugin_add" => {
                let id = args["source"].as_str().unwrap().split('@').next().unwrap();
                let plugins = s.view["plugins"].as_array_mut().unwrap();
                plugins.retain(|p| p["id"] != *id);
                plugins.push(plugin(id, Some("new")));
                return Ok(Value::Null);
            }
            "plugin_remove" => {
                s.view["plugins"].as_array_mut().unwrap().retain(|p| p["id"] != *id);
                return Ok(Value::Null);
            }
            "connect_linear" => s.view["linear"] = login("linear"),
            "disconnect_linear" => s.view["linear"] = Value::Null,
            "connect_tracker" | "disconnect_tracker" => {
                let account = if cmd == "connect_tracker" {
                    login(id)
                } else {
                    Value::Null
                };
                for p in s.view["plugins"].as_array_mut().unwrap() {
                    if p["id"] == *id {
                        p["account"] = account.clone();
                    }
                }
            }
            "set_issue_tracker" => {
                let on = s.view["on"].as_array_mut().unwrap();
                on.retain(|t| *t != args["tracker"]);
                if args["on"] == true {
                    on.push(args["tracker"].clone());
                }
            }
            _ => {}
        }
        Ok(s.view.clone())
    }

    const COMMANDS: [&str; 10] = [
        "get_integrations",
        "plugin_listings",
        "recheck_gh",
        "plugin_add",
        "plugin_remove",
        "connect_linear",
        "disconnect_linear",
        "connect_tracker",
        "disconnect_tracker",
        "set_issue_tracker",
    ];

    /// Draws `page` over a server that starts out holding `more`.
    fn open(more: Value, page: fn(&App) -> rune::El) -> (Runtime<App>, Held) {
        let mut base = json!({ "linear": null, "github": null, "gitlab": null, "gitlabReading": false, "off": [], "on": [], "plugins": [] });
        base.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let server: Held = Arc::new(Mutex::new(Server {
            view: base,
            ..Server::default()
        }));
        let mut app = App::with_parts(&[&IssueData, &TrackerSettings]);
        let held = server.clone();
        app.answer_with(&COMMANDS, move |cmd, args| answer(&held, cmd, args));
        app.stage((900.0, 760.0), page);
        IssueData.connected(&mut app);
        let mut rt = ui_base::offscreen(app);
        rt.frame(0.0);
        rt.frame(0.1);
        (rt, server)
    }

    fn settings(app: &App) -> rune::El {
        app.draw(Place::SettingsTab("integrations")).unwrap()
    }

    fn first(app: &App) -> rune::El {
        app.draw(Place::FirstTracker).unwrap()
    }

    fn switch(app: &App) -> rune::El {
        app.draw(Place::TrackerSwitch).unwrap_or_else(rune::el)
    }

    fn press(rt: &mut Runtime<App>, name: &str) {
        rt.click_by_role("button", name);
        rt.frame(0.1);
    }

    fn has(rt: &Runtime<App>, name: &str) -> bool {
        !rt.find_all_by_role("button", name).is_empty()
    }

    fn last(server: &Held, cmd: &str) -> Option<Value> {
        let server = server.lock().unwrap();
        server
            .calls
            .iter()
            .rev()
            .find(|(c, _)| c == cmd)
            .map(|(_, args)| args.clone())
    }

    fn press_of(key: Key) -> KeyEvent {
        let mods = Mods::default();
        KeyEvent { key, mods }
    }

    fn typed(rt: &mut Runtime<App>, words: &str) {
        for c in words.chars() {
            rt.key(press_of(Key::Text(c.to_string())));
        }
        rt.frame(0.1);
    }

    fn enter(rt: &mut Runtime<App>) {
        rt.key(press_of(Key::Enter));
        rt.frame(0.1);
    }

    fn on(rt: &Runtime<App>) -> Vec<String> {
        let rows = data(&rt.state).trackers().on_issues();
        rows.into_iter().map(|r| tracker_id(r.id).into()).collect()
    }

    #[test]
    fn use_puts_one_already_signed_in_on_issues_and_picks_it() {
        let (mut rt, server) = open(json!({ "github": login("github") }), first);
        press(&mut rt, "Use GitHub");
        assert_eq!(
            last(&server, "set_issue_tracker"),
            Some(json!({ "tracker": "github", "on": true }))
        );
        assert_eq!(on(&rt), ["github"]);
        assert_eq!(rt.state.prefs.str("ade.issueTracker"), Some("github"));
    }

    #[test]
    fn a_refused_use_says_why_on_its_row() {
        let (mut rt, server) = open(json!({ "github": login("github") }), settings);
        server
            .lock()
            .unwrap()
            .refuses
            .insert("set_issue_tracker", "unknown command: set_issue_tracker");
        press(&mut rt, "Use GitHub");
        let row = state(&mut rt.state).row(&Spot::Settings.row("github"));
        assert_eq!((row.error.as_deref(), row.busy), (Some(FINISHING_UPDATE), false));
    }

    #[test]
    fn linear_takes_a_key_and_return() {
        let (mut rt, server) = open(json!({}), first);
        press(&mut rt, "Connect Linear");
        enter(&mut rt);
        assert_eq!(last(&server, "connect_linear"), None, "nothing to send yet");
        // The field has the focus already.
        typed(&mut rt, "lin_1");
        enter(&mut rt);
        assert_eq!(last(&server, "connect_linear"), Some(json!({ "key": "lin_1" })));
        assert!(state(&mut rt.state).dialog.is_none() && state(&mut rt.state).given.is_empty());
        assert_eq!(on(&rt), ["linear"]);
        assert_eq!(rt.state.prefs.str("ade.issueTracker"), Some("linear"));
    }

    #[test]
    fn a_refused_key_stays_with_the_trackers_own_words() {
        let (mut rt, server) = open(json!({}), settings);
        server
            .lock()
            .unwrap()
            .refuses
            .insert("connect_linear", "That key was refused.");
        press(&mut rt, "Connect Linear");
        typed(&mut rt, "bad");
        press(&mut rt, "Connect");
        let state = state(&mut rt.state);
        assert_eq!(state.given["key"].text, "bad");
        let (step, why) = state.dialog.as_ref().unwrap().error.clone().unwrap();
        assert_eq!((step, why.as_str()), (connect::Step::Form, "That key was refused."));
        // And the field is ready for another go.
        typed(&mut rt, "!");
        assert_eq!(crate::state(&mut rt.state).given["key"].text, "bad!");
    }

    #[test]
    fn a_try_from_the_button_keeps_the_caret_in_the_key() {
        let (mut rt, server) = open(json!({}), settings);
        server
            .lock()
            .unwrap()
            .refuses
            .insert("connect_linear", "That key was refused.");
        press(&mut rt, "Connect Linear");
        typed(&mut rt, "bad");
        assert_eq!(rt.presented_focus_key(), Some("connect/field/key/text"));
        press(&mut rt, "Connect");
        assert_eq!(rt.presented_focus_key(), Some("connect/field/key/text"));
        // And while it is checked.
        server.lock().unwrap().silent = Some("connect_linear");
        press(&mut rt, "Connect");
        assert_eq!(rt.presented_focus_key(), Some("connect/field/key/text"));
        typed(&mut rt, "more");
        assert_eq!(state(&mut rt.state).given["key"].text, "bad");
    }

    #[test]
    fn a_listed_plugin_is_added_then_asks_for_its_fields_in_turn() {
        let (mut rt, server) = open(json!({}), settings);
        press(&mut rt, "Connect jira");
        // It is the step's own button that has the focus.
        enter(&mut rt);
        assert_eq!(last(&server, "plugin_add"), Some(json!({ "source": "jira@new" })));
        typed(&mut rt, "acme.example");
        // Past Get it, where buttons are Tab stops.
        for _ in 0..3 {
            if rt.presented_focus_key() != Some("connect/field/token/text") {
                rt.key(press_of(Key::Tab));
                rt.frame(0.1);
            }
        }
        typed(&mut rt, "t0ken");
        enter(&mut rt);
        assert_eq!(
            last(&server, "connect_tracker"),
            Some(json!({ "id": "jira", "fields": { "site": "acme.example", "token": "t0ken" } }))
        );
        assert_eq!(on(&rt), ["jira"]);
    }

    #[test]
    fn check_again_says_so_until_the_cli_is_signed_in() {
        let (mut rt, server) = open(json!({}), settings);
        press(&mut rt, "Connect GitHub");
        enter(&mut rt);
        let error = |rt: &mut Runtime<App>| state(&mut rt.state).dialog.as_ref()?.error.clone().map(|e| e.1);
        assert_eq!(error(&mut rt).as_deref(), Some("Not signed in to GitHub yet."));
        server.lock().unwrap().view["github"] = login("github");
        press(&mut rt, "Check again");
        assert!(state(&mut rt.state).dialog.is_none());
        assert_eq!(on(&rt), ["github"]);
    }

    #[test]
    fn check_again_blames_a_server_that_knows_no_gitlab() {
        let (mut rt, server) = open(json!({}), settings);
        server.lock().unwrap().view.as_object_mut().unwrap().remove("gitlab");
        press(&mut rt, "Connect GitLab");
        press(&mut rt, "Check again");
        let dialog = state(&mut rt.state).dialog.as_ref().unwrap();
        assert_eq!(dialog.error.as_ref().unwrap().1, FINISHING_UPDATE);
    }

    #[test]
    fn check_again_keeps_github_from_a_server_with_no_list_of_its_own() {
        let (mut rt, server) = open(json!({}), settings);
        {
            let mut server = server.lock().unwrap();
            server.view = json!({ "linear": null, "github": login("github") });
            server
                .refuses
                .insert("set_issue_tracker", "unknown command: set_issue_tracker");
        }
        press(&mut rt, "Connect GitHub");
        press(&mut rt, "Check again");
        assert!(state(&mut rt.state).dialog.is_none());
        assert_eq!(on(&rt), ["github"]);
    }

    #[test]
    fn disconnect_asks_first_and_cancel_keeps_it() {
        let (mut rt, server) = open(json!({ "linear": login("linear") }), settings);
        press(&mut rt, "Disconnect");
        press(&mut rt, "Cancel");
        assert_eq!(
            (on(&rt), last(&server, "disconnect_linear")),
            (vec!["linear".to_string()], None)
        );
        press(&mut rt, "Disconnect");
        press(&mut rt, "Disconnect");
        assert!(on(&rt).is_empty());
        // Its row went, and the question with it.
        assert!(state(&mut rt.state).rows.is_empty());
    }

    #[test]
    fn github_keeps_its_sign_in_when_it_is_taken_off() {
        let on_page = json!({ "github": login("github"), "on": ["github"] });
        let (mut rt, server) = open(on_page, settings);
        press(&mut rt, "Disconnect");
        press(&mut rt, "Disconnect");
        assert_eq!(
            last(&server, "set_issue_tracker"),
            Some(json!({ "tracker": "github", "on": false }))
        );
        assert!(has(&rt, "Use GitHub"));
    }

    #[test]
    fn a_connected_plugin_lets_go_of_its_account_before_it_is_removed() {
        let mut jira = plugin("jira", Some("new"));
        jira["account"] = login("jira");
        let (mut rt, server) = open(json!({ "plugins": [jira] }), settings);
        press(&mut rt, "Update or remove the jira plugin");
        rt.click_by_role("menuitem", "Remove plugin");
        rt.frame(0.1);
        press(&mut rt, "Remove");
        let calls: Vec<_> = server.lock().unwrap().calls.iter().map(|c| c.0.clone()).collect();
        let at = |cmd: &str| calls.iter().position(|c| c == cmd).unwrap();
        assert!(at("disconnect_tracker") < at("plugin_remove"));
        assert!(on(&rt).is_empty());
        assert!(data(&rt.state).plugins().get(tracker_of_id("jira")).is_none());
    }

    #[test]
    fn an_update_is_offered_only_where_the_listing_has_moved_on() {
        for (listed, offered) in [(Some("old"), true), (Some("new"), false), (None, false)] {
            let (mut rt, server) = open(json!({ "plugins": [plugin("jira", listed)] }), settings);
            press(&mut rt, "Update or remove the jira plugin");
            assert_eq!(
                rt.find_all_by_role("menuitem", "Update plugin").len(),
                offered as usize,
                "{listed:?}"
            );
            if offered {
                rt.click_by_role("menuitem", "Update plugin");
                rt.frame(0.1);
                assert_eq!(last(&server, "plugin_add"), Some(json!({ "source": "jira@new" })));
                let jira = data(&rt.state).plugins().get(tracker_of_id("jira"));
                assert_eq!(jira.unwrap().listed.as_deref(), Some("new"));
            }
        }
    }

    #[test]
    fn show_more_brings_the_rest_and_goes() {
        let (mut rt, _) = open(json!({}), settings);
        assert!(!has(&rt, "Connect d"));
        press(&mut rt, "Show 2 more");
        assert!(has(&rt, "Connect d") && !has(&rt, "Show 2 more"));
    }

    #[test]
    fn the_first_tracker_on_leaves_the_list_and_a_dialog_as_they_were() {
        let (mut rt, server) = open(json!({}), settings);
        press(&mut rt, "Show 2 more");
        press(&mut rt, "Connect Linear");
        typed(&mut rt, "half");
        server.lock().unwrap().view["on"] = json!(["github"]);
        rt.update(|app, _| ui_issues::read_trackers(app));
        rt.frame(0.1);
        assert_eq!(on(&rt), ["github"]);
        assert_eq!(state(&mut rt.state).given["key"].text, "half");
        // What is behind the dialog can't be found until it goes.
        press(&mut rt, "Cancel");
        assert!(has(&rt, "Connect d") && has(&rt, "Disconnect"));
    }

    #[test]
    fn a_plugins_question_goes_with_its_menu() {
        let mut jira = plugin("jira", None);
        jira["account"] = login("jira");
        let (mut rt, _) = open(json!({ "plugins": [jira] }), settings);
        press(&mut rt, "Update or remove the jira plugin");
        rt.click_by_role("menuitem", "Remove plugin");
        rt.frame(0.1);
        press(&mut rt, "Disconnect");
        press(&mut rt, "Cancel");
        assert!(has(&rt, "Update or remove the jira plugin") && !has(&rt, "Remove"));
    }

    #[test]
    fn the_first_screen_is_as_it_was_left_until_a_tracker_is_on() {
        let (mut rt, server) = open(json!({ "github": login("github") }), first);
        server.lock().unwrap().refuses.insert("set_issue_tracker", "No.");
        press(&mut rt, "Show 2 more");
        press(&mut rt, "Use GitHub");
        rt.update(|app, _| app.stage((900.0, 760.0), |_| rune::el()));
        rt.frame(0.1);
        rt.frame(0.1);
        rt.update(|app, _| app.stage((900.0, 760.0), first));
        rt.frame(0.1);
        assert!(has(&rt, "Connect d"));
        assert_eq!(state(&mut rt.state).rows["first/github"].error.as_deref(), Some("No."));
        server.lock().unwrap().view["on"] = json!(["github"]);
        rt.update(|app, _| ui_issues::read_trackers(app));
        let state = state(&mut rt.state);
        assert!(state.rows.is_empty() && !state.lists[Spot::First as usize].all);
    }

    #[test]
    fn a_sign_in_picks_its_tracker_though_another_landed_first() {
        let (mut rt, _) = open(json!({}), first);
        press(&mut rt, "Connect Linear");
        rt.update(|app, tx| {
            let landed = connect::landed(app, connect::Step::Form);
            connect::drop_dialog(app);
            landed(app, None, tx);
        });
        assert_eq!(rt.state.prefs.str("ade.issueTracker"), Some("linear"));
    }

    #[test]
    fn the_switch_picks_another_tracker_and_leads_to_settings() {
        let two = json!({ "linear": login("linear"), "github": login("github"), "on": ["github"] });
        let (mut rt, _) = open(two, switch);
        press(&mut rt, "Tracker: Linear");
        let item = ["menuitemradio", "menuitemcheckbox", "menuitem"]
            .into_iter()
            .find(|role| !rt.find_all_by_role(role, "GitHub").is_empty())
            .expect("GitHub is in the menu");
        rt.click_by_role(item, "GitHub");
        rt.frame(0.1);
        assert_eq!(rt.state.prefs.str("ade.issueTracker"), Some("github"));
        press(&mut rt, "Tracker: GitHub");
        rt.click_by_role("menuitem", "Add a tracker");
        rt.frame(0.1);
        assert!(rt.state.nav.settings_open());
    }

    #[test]
    fn a_page_that_goes_takes_its_question_with_it() {
        let (mut rt, _) = open(json!({ "linear": login("linear") }), settings);
        press(&mut rt, "Disconnect");
        rt.update(|app, _| app.stage((900.0, 760.0), |_| rune::el()));
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(state(&mut rt.state).rows.is_empty());
    }

    #[test]
    fn escape_shuts_the_dialog_unless_an_answer_is_out() {
        let (mut rt, server) = open(json!({}), settings);
        server.lock().unwrap().silent = Some("connect_linear");
        press(&mut rt, "Connect Linear");
        rt.update(|app, _| scene::checking(app));
        rt.frame(0.1);
        rt.key(press_of(Key::Escape));
        rt.frame(0.1);
        assert!(state(&mut rt.state).dialog.is_some());
        // Another change lands, and nothing is out any more.
        rt.update(|app, _| ui_issues::set_tracker_on(app, IssueTracker::Github, false, |_, _, _| {}));
        rt.frame(0.1);
        rt.key(press_of(Key::Escape));
        rt.frame(0.1);
        assert!(state(&mut rt.state).dialog.is_none());
    }
}
