//! Puts Dray on a server that has none, over the login it was added with: asks
//! what is there, offers what is missing, installs it, connects, then lists the
//! logins. One dialog for the whole first meeting, since every step after the
//! first needs the answer of the one before.

use rune::{El, ScrollSpec, Tx, col, icon, row, text};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Dialog, Layer, Size, Variant, spinner, switch};
use ui_base::theme::ScrollBar;
use ui_base::{App, Place, Reply, Value, error_text, json, radius, stand_in, type_};
use ui_settings_rows::{Heading, command_chip, with_heading};

use crate::wire::{Fix, Row, Survey, rows};
use crate::{State, add, state};

/// Lines of install output kept on screen; a package manager can print
/// thousands, and only the end says how it went.
const LOG_LINES: usize = 400;
const LOG: &str = "server-setup/log";

/// How the server is connected once Dray is on it.
#[derive(Clone, Debug)]
pub enum Connect {
    /// Not saved yet: added now, under this name.
    Add {
        name: Option<String>,
        org: Option<LinkedOrg>,
    },
    /// Saved, by its id.
    Saved(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Looking,
    Picking(Survey),
    Installing,
    /// The server's id, once the connect has answered with it.
    Connecting(Option<String>),
    SigningIn(String),
}

pub struct Setup {
    /// Which dialog a reply was asked by, so one closed meanwhile hears nothing.
    pub run: u64,
    pub line: String,
    pub name: String,
    pub connect: Connect,
    pub step: Step,
    pub error: Option<String>,
    pub picks: Vec<String>,
    /// Each line as [`break_all`] leaves it.
    pub log: Vec<String>,
    /// Whether an install is out, whose lines the log takes.
    pub printing: bool,
    /// Picks still missing after an install that otherwise worked: `dray setup`
    /// warns and carries on, so its exit code alone would lose them.
    pub unfinished: Vec<String>,
}

impl Setup {
    fn new(run: u64, line: String, name: String, connect: Connect) -> Setup {
        Setup {
            run,
            line,
            name,
            connect,
            step: Step::Looking,
            error: None,
            picks: Vec::new(),
            log: Vec::new(),
            printing: false,
            unfinished: Vec::new(),
        }
    }

    /// The row's own sentence once its connect gave up. Its old "not installed"
    /// can still be on screen for the moment before the new connect is announced.
    fn connect_error<'a>(&self, servers: &'a [Row]) -> Option<&'a str> {
        let Step::Connecting(Some(id)) = &self.step else {
            return None;
        };
        let row = servers.iter().find(|s| s.id == *id)?;
        let gave_up = row.status == "disconnected" && row.fix != Some(Fix::Install);
        row.error.as_deref().filter(|_| gave_up)
    }

    fn linux(&self) -> bool {
        !matches!(&self.step, Step::Picking(survey) if survey.os != "Linux")
    }

    fn title(&self) -> String {
        let name = &self.name;
        match self.step {
            Step::SigningIn(_) => format!("Sign in on {name}"),
            _ if self.linux() => format!("Install Dray on {name}"),
            _ => format!("{name} can't run Dray"),
        }
    }

    fn about(&self) -> String {
        let name = &self.name;
        let extras = match &self.step {
            Step::SigningIn(_) => {
                return "Dray is running there. Each agent needs its own login on that machine.".into();
            }
            Step::Picking(survey) if survey.os != "Linux" => {
                return format!("Dray's server needs Linux, and {name} runs {}.", os_name(&survey.os));
            }
            Step::Picking(survey) => {
                let picked = survey.tools.iter().filter(|t| self.picks.contains(&t.id));
                listed(&picked.map(|t| t.name.as_str()).collect::<Vec<_>>())
            }
            _ => String::new(),
        };
        let along = if extras.is_empty() {
            extras
        } else {
            format!(", along with {extras}")
        };
        format!("Dray isn't on {name} yet. It has to be installed there{along}.")
    }
}

/// `uname -s` as people say it.
fn os_name(os: &str) -> &str {
    match os {
        "Darwin" => "macOS",
        "" => "something else",
        os => os,
    }
}

/// "a", "a and b", "a, b and c".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// Sets up a server Add server reached and found no Dray on.
pub fn open_new(app: &mut App, line: String, name: String, org: Option<LinkedOrg>) {
    let shown = if name.is_empty() {
        without_ssh(&line).to_string()
    } else {
        name.clone()
    };
    let name = (!name.is_empty()).then_some(name);
    open(app, line, shown, Connect::Add { name, org });
}

/// The line as its login alone: `/^ssh\s+/` taken off.
fn without_ssh(line: &str) -> &str {
    match line.strip_prefix("ssh") {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => line,
    }
}

pub fn open(app: &mut App, line: String, name: String, connect: Connect) {
    let state = app.part_mut::<State>();
    state.runs += 1;
    state.setup = Some(Setup::new(state.runs, line, name, connect));
    look(app);
}

/// The dialog a reply belongs to, or `None` once it has gone.
fn asked(app: &mut App, run: u64) -> Option<&mut Setup> {
    app.part_mut::<State>().setup.as_mut().filter(|s| s.run == run)
}

fn look(app: &mut App) {
    let Some(setup) = &mut app.part_mut::<State>().setup else {
        return;
    };
    setup.step = Step::Looking;
    setup.error = None;
    let run = setup.run;
    let args = json!({ "line": setup.line });
    app.call("survey_server", args, move |app, reply, _| {
        let Some(setup) = asked(app, run) else { return };
        match reply.map(|v| read_survey(&v)) {
            Ok(survey) => {
                // git is on by default, since Dray needs it, unless this login cannot install it.
                let wants = survey.tools.iter().any(|t| t.id == "git" && !t.found) && !needs_root(&survey);
                setup.picks = if wants { vec!["git".into()] } else { Vec::new() };
                setup.step = Step::Picking(survey);
            }
            Err(e) => setup.error = Some(error_text(&e)),
        }
    });
}

fn read_survey(value: &Value) -> Survey {
    serde::Deserialize::deserialize(value).unwrap_or_default()
}

/// Whether git takes admin rights this login has not got.
fn needs_root(survey: &Survey) -> bool {
    survey.git_command.as_ref().is_some_and(|c| !c.is_empty())
}

/// What an install was pressed with. It goes by these to the end, since it runs
/// on where its dialog has gone or another is open, as React's does.
#[derive(Clone)]
pub struct Job {
    run: u64,
    line: String,
    picks: Vec<String>,
    connect: Connect,
}

pub fn job(app: &mut App) -> Option<Job> {
    let setup = app.part_mut::<State>().setup.as_ref()?;
    Some(Job {
        run: setup.run,
        line: setup.line.clone(),
        picks: setup.picks.clone(),
        connect: setup.connect.clone(),
    })
}

pub fn install(app: &mut App) {
    let Some(job) = job(app) else { return };
    if let Some(setup) = asked(app, job.run) {
        setup.step = Step::Installing;
        setup.error = None;
        setup.unfinished.clear();
        setup.log.clear();
        setup.printing = true;
    }
    let args = json!({ "line": job.line, "picks": job.picks });
    app.call("install_on_server", args, move |app, reply, _| ran(app, job, reply));
}

pub fn ran(app: &mut App, job: Job, reply: Reply) {
    if let Err(e) = reply {
        return installed(app, job, Err(e));
    }
    let args = json!({ "line": job.line });
    app.call("survey_server", args, move |app, reply, _| installed(app, job, reply));
}

/// The install over: `after` is the survey read behind it, or why it failed.
fn installed(app: &mut App, job: Job, after: Reply) {
    if let Some(setup) = asked(app, job.run) {
        setup.printing = false;
    }
    let after = match after {
        Ok(after) => read_survey(&after),
        Err(e) => return fail(asked(app, job.run), error_text(&e)),
    };
    let missing: Vec<_> = after
        .tools
        .iter()
        .filter(|t| job.picks.contains(&t.id) && !t.found)
        .collect();
    if missing.is_empty() {
        return connect(app, job);
    }
    let Some(setup) = asked(app, job.run) else { return };
    let names: Vec<_> = missing.iter().map(|t| t.name.as_str()).collect();
    setup.error = Some(format!(
        "{} did not install. Why is in the output above.",
        names.join(", ")
    ));
    setup.picks = missing.iter().map(|t| t.id.clone()).collect();
    setup.unfinished = setup.picks.clone();
}

fn fail(setup: Option<&mut Setup>, why: String) {
    if let Some(setup) = setup {
        setup.error = Some(why);
    }
}

fn finish(app: &mut App) {
    if let Some(job) = job(app) {
        connect(app, job);
    }
}

fn connect(app: &mut App, job: Job) {
    if let Some(setup) = asked(app, job.run) {
        setup.step = Step::Connecting(None);
        setup.error = None;
    }
    let (cmd, args) = match &job.connect {
        Connect::Add { name, .. } => ("add_ssh_server", json!({ "line": job.line, "name": name })),
        Connect::Saved(id) => ("set_server_on", json!({ "id": id, "on": true })),
    };
    app.call(cmd, args, move |app, reply, tx| {
        let added = match reply {
            Ok(added) => added,
            Err(e) => return fail(asked(app, job.run), error_text(&e)),
        };
        let id = match job.connect {
            Connect::Add { org, .. } => {
                let id = add::added_id(&added);
                add::link(app, id.clone(), org, tx);
                id
            }
            Connect::Saved(id) => id,
        };
        if let Some(setup) = asked(app, job.run) {
            setup.step = Step::Connecting(Some(id));
            follow(app);
        }
    });
}

/// The link is back. The rows heard before it dropped say nothing now, and the
/// one this waits on may have come up without it.
pub fn reconnected(app: &mut App) {
    let state = app.part_mut::<State>();
    state.servers = None;
    if matches!(&state.setup, Some(s) if matches!(s.step, Step::Connecting(Some(_)))) {
        follow(app);
    }
}

/// Reads the server list where none has been heard yet: the row this waits on
/// may have come up before anything was listening.
fn follow(app: &mut App) {
    if app.part_mut::<State>().servers.is_some() {
        return settle(app);
    }
    app.call("list_servers", json!({}), |app, reply, _| {
        let state = app.part_mut::<State>();
        if let (None, Ok(list)) = (&state.servers, reply) {
            state.servers = Some(rows(&list));
        }
        settle(app);
    });
}

/// The row going green is the answer, whichever way the connect was asked for.
pub fn settle(app: &mut App) {
    let state = app.part_mut::<State>();
    let Some(setup) = &mut state.setup else { return };
    let Step::Connecting(Some(id)) = &setup.step else {
        return;
    };
    let up = |s: &Row| s.id == *id && s.status == "connected";
    if state.servers.iter().flatten().any(up) {
        setup.step = Step::SigningIn(id.clone());
    }
}

/// One line of an install, which may be another dialog's.
pub fn printed(app: &mut App, payload: &Value, tx: &mut Tx) {
    let Some(setup) = &mut app.part_mut::<State>().setup else {
        return;
    };
    if !setup.printing || payload["line"].as_str() != Some(&setup.line) {
        return;
    }
    let over = (setup.log.len() + 1).saturating_sub(LOG_LINES);
    setup.log.drain(..over);
    setup.log.push(break_all(payload["text"].as_str().unwrap_or_default()));
    tx.scroll_to_bottom_instant(LOG);
}

fn close(app: &mut App) {
    app.part_mut::<State>().setup = None;
}

pub fn view(app: &App, layer: &mut Layer) {
    let Some(held) = state(app) else { return };
    let Some(setup) = held.setup.as_ref() else {
        return;
    };
    let look = app.look();
    let servers = held.servers.as_deref().unwrap_or_default();
    let error = setup.error.as_deref().or(setup.connect_error(servers));

    let mut dialog = Dialog::new("server-setup", setup.title())
        .description(setup.about())
        .held()
        .no_cross();
    let mut heading = Heading::default();
    match &setup.step {
        Step::Picking(survey) if setup.linux() => dialog = dialog.child(picks(app, setup, survey)),
        Step::Installing => dialog = dialog.child(log(app, setup)),
        Step::Connecting(_) if !setup.log.is_empty() => dialog = dialog.child(log(app, setup)),
        Step::SigningIn(id) => {
            let (rows, asked) = with_heading(|| logins(app, id));
            heading = asked;
            dialog = dialog.child(rows);
        }
        _ => {}
    }
    let waiting = match setup.step {
        Step::Looking => Some(format!("Looking at {}…", setup.name)),
        Step::Installing => Some("Installing…".into()),
        Step::Connecting(_) => Some("Starting the server…".into()),
        _ => None,
    };
    let said = |words: String, ink| text(words).font(type_::UI).color(ink).wrap();
    if let Some(error) = error {
        dialog = dialog.child(said(error.into(), look.c.destructive).selectable(true));
    } else if let Some(waiting) = waiting {
        let ink = look.c.muted_foreground;
        dialog = dialog.child(
            row()
                .gap(8.0)
                .items_center()
                .child(spinner(14.0, ink))
                .child(said(waiting, ink)),
        );
    }
    // Drawn with nothing in it too, as React's is, which keeps its gap.
    dialog
        .child(foot(app, setup, error, heading))
        .build(look, layer, |_: &mut App, _| {});
}

fn picks(app: &App, setup: &Setup, survey: &Survey) -> El {
    let look = app.look();
    let muted = |words: &str| text(words).font(type_::UI).color(look.c.muted_foreground).wrap();
    let tools = survey.tools.iter().map(|tool| {
        let by_hand = tool.id == "git" && needs_root(survey);
        let end = if tool.found {
            Some(
                row()
                    .gap(4.0)
                    .items_center()
                    .child(icon(&lucide::CHECK, 14.0).color(look.c.muted_foreground))
                    .child(muted("Installed")),
            )
        } else if by_hand {
            None
        } else {
            let (key, id) = (format!("server-setup/tool/{}", tool.id), tool.id.clone());
            let on = setup.picks.contains(&tool.id);
            Some(
                switch(look, &key, &format!("Install {}", tool.name), on)
                    .on_press(move |app: &mut App| toggle(app, &id)),
            )
        };
        let name = text(tool.name.clone())
            .font(type_::UI)
            .color(look.var("--popover-foreground"))
            .grow(1.0);
        let mut tall = col()
            .min_h(36.0)
            .justify_center()
            .gap(6.0)
            .py(4.0)
            .child(row().items_center().gap(12.0).child(name).children(end));
        if by_hand && !tool.found {
            let command = survey.git_command.as_deref().unwrap_or_default();
            let again = Button::new("server-setup/look")
                .label("Look again")
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .build(look)
                .on_press(|app: &mut App| self::look(app));
            tall = tall
                .child(muted(
                    "Dray needs git, and installing it there takes admin rights. Run this on the server, then look again:",
                ))
                .child(
                    row()
                        .items_center()
                        .gap(8.0)
                        .child(
                            command_chip(app, "server-setup/git", command)
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(again),
                );
        }
        tall
    });
    col().child(muted("Also install:").pb(4.0)).children(tools)
}

pub fn toggle(app: &mut App, id: &str) {
    let Some(setup) = &mut app.part_mut::<State>().setup else {
        return;
    };
    match setup.picks.iter().position(|p| p == id) {
        Some(at) => drop(setup.picks.remove(at)),
        None => setup.picks.push(id.into()),
    }
}

/// CSS's `break-all`: a line fills before it breaks, inside a word or not.
/// Rune breaks words only when one is too long alone, so each letter is given
/// a zero-width space to break at. Done as a line arrives, never while drawing.
pub fn break_all(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 4);
    let mut last = '\n';
    for c in text.chars() {
        if last != '\n' && c != '\n' {
            out.push(BREAK);
        }
        out.push(c);
        last = c;
    }
    out
}

pub const BREAK: char = '\u{200b}';

fn log(app: &App, setup: &Setup) -> El {
    let look = app.look();
    let lines = if setup.log.is_empty() {
        "Logging in…".into()
    } else {
        setup.log.join("\n")
    };
    col()
        .key(LOG)
        .max_h(224.0)
        .scroll(ScrollSpec::stick_bottom())
        .radius(radius::MD)
        .border(1.0, if look.dark { look.c.input } else { look.c.border })
        .border_layout()
        .px(8.0)
        .py(6.0)
        .child(
            text(lines)
                .font(type_::CODE)
                .color(look.c.muted_foreground)
                .selectable(true)
                .selection_copy(|picked| Some(picked.text().replace(BREAK, "")))
                .wrap_anywhere(),
        )
        .scroll_bar_styled(look.scroll_bar())
}

/// The accounts job's rows for this one server, in half the window at most.
fn logins(app: &App, id: &str) -> El {
    let rows = app
        .draw(Place::ServerAgents(id))
        .unwrap_or_else(|| col().h(120.0).child(stand_in(app.look(), "Accounts")));
    col()
        .key("server-setup/logins")
        .max_h(app.window.get().size.1 / 2.0)
        .scroll(ScrollSpec::default())
        .child(rows)
        .scroll_bar_styled(app.look().scroll_bar())
}

/// React's `autoFocus`, which takes hold as the button appears. Rune's own only
/// counts as the dialog opens, and these come steps later.
fn focused(key: &str, button: El) -> El {
    let key = format!("server-setup/{key}");
    button.on_mount(move |_: &mut App, tx: &mut Tx| {
        let ring = tx.focus_visible();
        tx.focus(key.clone(), ring);
    })
}

fn foot(app: &App, setup: &Setup, error: Option<&str>, heading: Heading) -> El {
    let look = app.look();
    let button = |key: &str, label: &str, variant| {
        Button::new(format!("server-setup/{key}"))
            .label(label)
            .variant(variant)
            .build(look)
    };
    let again = |act: fn(&mut App)| button("again", "Try again", Variant::Default).on_press(act);
    let foot = row().items_center().justify_end().gap(8.0);
    match &setup.step {
        Step::Picking(_) if !setup.linux() => foot
            .child(focused("close", button("close", "Close", Variant::Default)).on_press(|app: &mut App| close(app))),
        // The footer takes Refresh and the form's back arrow, which on the page sit in its heading.
        Step::SigningIn(_) => {
            let form_open = !heading.leads.is_empty();
            let slot = row()
                .items_center()
                .gap(4.0)
                .children(heading.leads)
                .children(heading.actions);
            // Not while one agent's form is up: Done there reads as done with
            // that agent, and closes the logins the others still need.
            let done = (!form_open).then(|| {
                focused("done", button("done", "Done", Variant::Default)).on_press(|app: &mut App| close(app))
            });
            foot.child(slot).child(ui_base::kit::grow()).children(done)
        }
        step => {
            // Closing mid-install would leave a half-set-up server with nothing on
            // screen saying so; the run carries on there either way. A failure lets go.
            let locked = matches!(step, Step::Installing | Step::Connecting(_)) && error.is_none();
            // What the dialog opens on, as Radix picks the first control.
            let cancel = (!locked).then(|| {
                button("cancel", "Cancel", Variant::Ghost)
                    .autofocus()
                    .on_press(|app: &mut App| close(app))
            });
            let without = (*step == Step::Installing && !setup.unfinished.is_empty())
                .then(|| button("without", "Continue without", Variant::Ghost).on_press(|app: &mut App| finish(app)));
            let go = match step {
                Step::Picking(_) => {
                    Some(button("install", "Install", Variant::Default).on_press(|app: &mut App| install(app)))
                }
                Step::Looking if error.is_some() => Some(again(self::look)),
                Step::Installing if error.is_some() => Some(again(install)),
                Step::Connecting(_) if error.is_some() => Some(again(finish)),
                _ => None,
            };
            foot.children(cancel).children(without).children(go)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Tool;

    fn at(step: Step) -> Setup {
        let connect = Connect::Saved("vps1".into());
        Setup {
            step,
            ..Setup::new(1, "ssh root@vps".into(), "vps".into(), connect)
        }
    }

    fn survey(os: &str, tools: &[(&str, &str, bool)]) -> Survey {
        let tool = |(id, name, found): &(&str, &str, bool)| Tool {
            id: id.to_string(),
            name: name.to_string(),
            found: *found,
        };
        Survey {
            os: os.into(),
            tools: tools.iter().map(tool).collect(),
            git_command: None,
        }
    }

    #[test]
    fn names_read_as_a_sentence() {
        assert_eq!(listed(&[]), "");
        assert_eq!(listed(&["git"]), "git");
        assert_eq!(listed(&["git", "Codex"]), "git and Codex");
        assert_eq!(listed(&["git", "Codex", "pi"]), "git, Codex and pi");
    }

    #[test]
    fn the_description_names_the_picks_and_a_machine_that_cannot() {
        let tools = [("git", "git", false), ("gh", "GitHub CLI", false)];
        let mut setup = at(Step::Picking(survey("Linux", &tools)));
        assert_eq!(setup.about(), "Dray isn't on vps yet. It has to be installed there.");
        setup.picks = vec!["gh".into(), "git".into()];
        assert_eq!(
            setup.about(),
            "Dray isn't on vps yet. It has to be installed there, along with git and GitHub CLI."
        );
        let mac = at(Step::Picking(survey("Darwin", &tools)));
        assert_eq!(mac.title(), "vps can't run Dray");
        assert_eq!(mac.about(), "Dray's server needs Linux, and vps runs macOS.");
        let unknown = at(Step::Picking(survey("", &tools)));
        assert_eq!(
            unknown.about(),
            "Dray's server needs Linux, and vps runs something else."
        );
    }

    #[test]
    fn a_connects_failure_shows_but_not_the_missing_dray_it_started_from() {
        let setup = at(Step::Connecting(Some("vps1".into())));
        let row = |fix| Row {
            id: "vps1".into(),
            status: "disconnected".into(),
            error: Some("gone".into()),
            fix,
        };
        assert_eq!(setup.connect_error(&[row(None)]), Some("gone"));
        assert_eq!(setup.connect_error(&[row(Some(Fix::Install))]), None);
        assert_eq!(at(Step::Connecting(None)).connect_error(&[row(None)]), None);
    }

    #[test]
    fn a_log_line_can_break_between_any_two_letters_and_reads_the_same() {
        let broken = break_all("ab\ncd");
        assert_eq!(broken, "a\u{200b}b\nc\u{200b}d");
        assert_eq!(broken.replace(BREAK, ""), "ab\ncd");
    }

    #[test]
    fn a_server_with_no_name_goes_by_its_login() {
        assert_eq!(without_ssh("ssh   root@vps"), "root@vps");
        assert_eq!(without_ssh("sshd@vps"), "sshd@vps");
    }
}
