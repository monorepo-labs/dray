use super::*;

fn saved() -> BaseSetup {
    serde_json::from_value(json!({
        "branch": "main", "runtime": "", "install": "pnpm install",
        "apps": [
            { "name": "docs", "path": "apps/docs", "enabled": false, "build": "", "test": "" },
            { "name": "web", "path": "apps/web", "enabled": true, "build": "pnpm build", "test": "" },
        ],
        "env": ["DATABASE_URL"],
    }))
    .unwrap()
}

fn found() -> DetectedSetup {
    serde_json::from_value(json!({
        "runtime": "node 22", "install": "npm ci", "workspace": "pnpm",
        "apps": [{ "name": "web", "path": "apps/web", "build": "x", "test": "pnpm test" }],
        "env": ["DATABASE_URL", "STRIPE_KEY"],
    }))
    .unwrap()
}

fn page() -> Page {
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.fill(Some(&saved()), Some(&found()));
    page
}

fn var(name: &str, value: &str) -> EnvEdit {
    EnvEdit {
        name: name.into(),
        value: Some(value.into()),
        ..EnvEdit::default()
    }
}

#[test]
fn fills_the_gaps_and_opens_the_first_app_that_is_on() {
    let page = page();
    assert_eq!(page.runtime.text, "node 22");
    assert_eq!(page.install.text, "pnpm install");
    assert_eq!(page.open, HashSet::from(["apps/web".to_string()]));
    assert_eq!(
        page.detected,
        BTreeSet::from(["runtime".to_string(), "apps/web:test".to_string()])
    );
    assert!(page.env[0].saved && !page.env[1].saved);
}

#[test]
fn detection_never_overwrites_an_edit() {
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.fill(Some(&saved()), None);
    page.install = TextEdit::new("make");
    page.typed(Field::Install);
    page.fill(Some(&saved()), Some(&found()));
    assert_eq!(page.install.text, "make");
    assert_eq!(page.runtime.text, "");
}

#[test]
fn typing_in_a_field_takes_its_detected_mark() {
    let mut page = page();
    let id = page.apps[1].id;
    page.field(Field::Test(id)).unwrap().text = "make test".into();
    page.typed(Field::Test(id));
    assert_eq!(page.apps[1].app.test, "make test");
    assert_eq!(page.detected, BTreeSet::from(["runtime".to_string()]));
}

#[test]
fn a_pasted_name_replaces_the_one_there() {
    let mut page = page();
    assert_eq!(page.add_env(vec![var("DATABASE_URL", "pg"), var("NEW", "1")]), None);
    assert_eq!(page.env.len(), 3);
    assert_eq!(page.env[0].value.text, "pg");
    assert!(!page.env[0].saved);
}

#[test]
fn one_blank_row_at_a_time() {
    let mut page = page();
    let blank = page.add_env(vec![var("", "")]);
    assert_eq!(blank, page.env.last().map(|v| v.id));
    assert_eq!(page.add_env(vec![var("", "")]), None);
    assert_eq!(page.env.len(), 3);
}

#[test]
fn a_variables_name_keeps_what_a_shell_takes() {
    let mut page = page();
    let id = page.env[1].id;
    page.var(id).unwrap().name = TextEdit::new("MY-KEY é1");
    page.var(id).unwrap().name.set_caret(4);
    page.named_var(id);
    let name = &page.env[1].name;
    assert_eq!((name.text.as_str(), name.focus), ("MYKEY1", 3));
}

#[test]
fn a_saved_value_shows_and_hides() {
    let mut page = page();
    page.revealed = Some(serde_json::from_value(json!({ "DATABASE_URL": "pg" })).unwrap());
    page.toggle_shown("DATABASE_URL");
    assert_eq!(page.env[0].value.text, "pg");
    assert!(page.env[0].saved);
    page.toggle_shown("DATABASE_URL");
    assert_eq!(page.env[0].value.text, "");
}

#[test]
fn saves_only_what_was_typed() {
    let mut page = page();
    page.add_env(vec![var("", "lost")]);
    let id = page.add_app();
    page.app(id).unwrap().name = TextEdit::new("api");
    page.name_app(id);
    let setup = page.setup();
    assert_eq!(
        setup["env"],
        json!([{ "name": "DATABASE_URL", "value": null }, { "name": "STRIPE_KEY", "value": "" }])
    );
    assert_eq!(setup["apps"][2]["name"], "api");
    assert_eq!(setup["apps"][2]["path"], "app-3");
    assert_eq!(setup["workspace"], "pnpm");
    assert_eq!(setup["branch"], "main");
}

#[test]
fn nothing_saves_before_the_base_is_read() {
    let mut page = page();
    assert!(page.held());
    page.base = Some(None);
    assert!(!page.held());
    page.busy = true;
    assert!(page.held());
}

#[test]
fn a_shown_value_and_its_row_outlive_detection() {
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.fill(Some(&saved()), None);
    page.revealed = Some(serde_json::from_value(json!({ "DATABASE_URL": "pg" })).unwrap());
    page.toggle_shown("DATABASE_URL");
    let ids = (page.env[0].id, page.apps[1].id);
    page.fill(Some(&saved()), Some(&found()));
    assert_eq!(page.env[0].value.text, "pg");
    assert_eq!((page.env[0].id, page.apps[1].id), ids);
}

#[test]
fn an_app_added_before_the_first_read_leaves_a_saved_one_of_its_number() {
    let mut had = saved();
    had.apps[0].path = "app-1".into();
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.add_app();
    page.fill_first(Some(&had));
    let paths: Vec<_> = page.apps.iter().map(|a| a.app.path.as_str()).collect();
    assert_eq!(paths, ["app-3", "app-1", "apps/web"]);
    assert_eq!(page.apps[1].app.name, "docs");
    assert_eq!(page.open, HashSet::from(["app-3".to_string()]));
}

/// `typedOverSaved`, "numbers a new app past a saved one, never over it".
#[test]
fn each_app_added_early_takes_a_number_of_its_own() {
    let mut had = saved();
    had.apps.truncate(1);
    had.apps[0].path = "app-1".into();
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.add_app();
    page.add_app();
    page.fill_first(Some(&had));
    let paths: Vec<_> = page.apps.iter().map(|a| a.app.path.as_str()).collect();
    assert_eq!(paths, ["app-2", "app-3", "app-1"]);
}

/// A page with these rows typed before its first read.
fn typed_early(rows: &[(&str, &str)]) -> Page {
    let mut page = Page::new(1, "boat", "acme/web", None);
    for (name, value) in rows {
        page.push_var(var(name, value));
    }
    page.touched = true;
    page.fill_first(Some(&saved()));
    page
}

/// `typedOverSaved`, "keeps everything saved that was not typed, secrets included".
#[test]
fn a_command_typed_early_keeps_the_rest() {
    let mut page = Page::new(1, "boat", "acme/web", None);
    page.runtime = TextEdit::new("node 24");
    page.typed(Field::Runtime);
    page.fill_first(Some(&saved()));
    let setup = page.setup();
    assert_eq!(
        (&setup["runtime"], &setup["install"]),
        (&json!("node 24"), &json!("pnpm install"))
    );
    assert_eq!(
        (&setup["branch"], &setup["apps"][1]["build"]),
        (&json!("main"), &json!("pnpm build"))
    );
    assert_eq!(setup["env"], json!([{ "name": "DATABASE_URL", "value": null }]));
}

/// `typedOverSaved`, "puts what was typed ahead of every saved row", and
/// `envToSave`, "sends a typed value ahead of the saved one".
#[test]
fn a_variable_typed_early_goes_ahead_of_the_saved_one() {
    let page = typed_early(&[("DATABASE_URL", "pg"), ("", "x")]);
    let names: Vec<_> = page.env.iter().map(|v| v.name.text.as_str()).collect();
    assert_eq!(names, ["DATABASE_URL", "", "DATABASE_URL"]);
    let typed = json!([{ "name": "DATABASE_URL", "value": "pg" }, { "name": "DATABASE_URL", "value": null }]);
    assert_eq!(page.setup()["env"], typed);
}

/// `envToSave`, "never lets a blank row erase a saved value".
#[test]
fn a_blank_variable_typed_early_erases_nothing() {
    let page = typed_early(&[("DATABASE_URL", ""), ("NEW", "")]);
    let kept = json!([{ "name": "NEW", "value": "" }, { "name": "DATABASE_URL", "value": null }]);
    assert_eq!(page.setup()["env"], kept);
}
