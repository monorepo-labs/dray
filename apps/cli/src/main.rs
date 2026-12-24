//! `dray` — run and manage Dray sessions from outside the app.
//!
//! Deliberately standalone. It links neither the app nor tokio: one connect,
//! one write, one read, exit. That keeps startup instant, which matters because
//! the usual caller is an agent shelling out to it — and it is what lets this
//! ship for linux, where there is no Dray app to be part of.
//!
//! Everything about *where* to connect lives in [`dray_proto::endpoint`], so
//! moving the app to a server changes one function and nothing here.

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

mod bot;
mod draft;
mod github;
mod issue;
mod machine;
mod library;
mod memory;
mod report;
mod routine;
mod plugin;
mod sandbox;
mod secret;
mod terminal;
mod transcription;
mod setup;
mod upload;
use draft::DraftCommand;
use dray_proto::{
    encode_line, AddVideo, AttachSession, BrowserAction, MergeCard, IssueCard, BrowserRequest, CreateSession, Envelope, Get, Is, IssueInput,
    LinkIssues, ListSessions, Locator, OnMachine, RenameSession, Request, Response, SendMessage, SessionRef,
    React, SessionSummary, SetAside, SetModel, SetNeed, SettleSession, ShareAction, ShareRequest,
    AskQuestion, MessageRef, QuestionRef, QuestionSummary,
};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The skill, embedded rather than downloaded at install time — a skill that
/// describes a different version of the CLI than the one installed is worse
/// than no skill, and fetching it separately is exactly how that happens.
const SKILL: &str = include_str!("../skill/SKILL.md");

const INSTALLER_URL: &str = "https://www.drayhq.com/install.sh";
/// install.sh's Windows twin, which `dray update` runs there.
const WINDOWS_INSTALLER_URL: &str = "https://www.drayhq.com/install.ps1";

#[derive(Parser)]
#[command(
    name = "dray",
    version,
    about = "Run and manage Dray sessions.",
    long_about = "Run and manage Dray sessions.\n\nDray runs coding agents in parallel, one \
                  session per piece of work. This creates those sessions from the command line, \
                  so an agent in one session can fan work out into several.\n\nRequires the Dray \
                  app to be running."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Run this on another machine, as `dray machine ls` names it. `session ls` also takes `all`. A session id finds
    /// its machine on its own.
    #[arg(long, global = true, value_name = "NAME")]
    machine: Option<String>,
}

/// `--machine`, read by [`send`] so every request can carry it.
static MACHINE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[derive(Subcommand)]
enum Command {
    /// Start, list and message sessions, and settle or rename them.
    #[command(subcommand, arg_required_else_help = true)]
    Session(SessionCommand),
    /// Tag a session with the issue its work is against.
    #[command(subcommand, arg_required_else_help = true)]
    Issue(IssueCommand),
    /// Save tasks for later, list them, and start or remove them.
    #[command(subcommand, arg_required_else_help = true)]
    Draft(DraftCommand),
    /// Make, list, message, rename and delete bots.
    #[command(subcommand, arg_required_else_help = true)]
    Bot(bot::BotCommand),
    /// Ask the user for a token or password privately, and find saved ones.
    #[command(subcommand, arg_required_else_help = true)]
    Secret(secret::SecretCommand),
    /// Drive this session's browser: open pages, read them, click and type.
    Browser(BrowserCommand),
    /// Read and drive this session's terminal tabs: run commands, read the screen. A step takes an idle one unless --tab names one.
    #[command(arg_required_else_help = true)]
    Terminal(terminal::TerminalArgs),
    /// Pin a question for the user in this chat's "Waiting on you" card until
    /// they answer it or dismiss it: `dray ask "Keep the cap or stream?"`.
    /// `dray ask ls` lists yours; `dray ask done <id>` takes one back.
    #[command(arg_required_else_help = true, args_conflicts_with_subcommands = true)]
    Ask(AskArgs),
    /// Put a video where this session's chat plays it.
    #[command(subcommand, arg_required_else_help = true)]
    Video(VideoCommand),
    /// Put a screenshot where this session's chat shows it.
    #[command(subcommand, arg_required_else_help = true)]
    Image(ImageCommand),
    /// Publish one of this session's dev servers as a public link, list the
    /// live ones, or stop one.
    #[command(arg_required_else_help = true, args_conflicts_with_subcommands = true)]
    Share(ShareArgs),
    // Hidden: it serves Dray's own contributors (#1501), and CONTRIBUTING.md is its doc.
    /// Upload screenshots or recordings for a Dray pull request and print a
    /// markdown line for each. For Dray contributors only. Signs in with
    /// `gh auth token` or GITHUB_TOKEN.
    #[command(arg_required_else_help = true, hide = true)]
    Upload(upload::Upload),
    /// The speech-to-text models on this machine's server: list, download,
    /// use, delete. Phones and desktops dictating here use the one in use.
    #[command(subcommand, arg_required_else_help = true)]
    Transcription(transcription::TranscriptionCommand),
    /// Sandboxes for tasks: connect a provider, sign in the logins bases
    /// carry, and set up, build and rebuild each project's base.
    #[command(arg_required_else_help = true)]
    Sandbox(sandbox::Sandbox),
    /// Plugins on this machine's server: add, list, check, remove. One brings
    /// in a sandbox provider or an issue tracker Dray doesn't build in.
    #[command(subcommand, arg_required_else_help = true)]
    Plugin(plugin::PluginCommand),
    /// The machines this one reaches: add, list, rename, connect, remove.
    #[command(subcommand, arg_required_else_help = true)]
    Machine(machine::MachineCommand),
    /// This machine's Dray server: install, start, stop, run in the foreground.
    #[command(subcommand, arg_required_else_help = true)]
    Server(setup::ServerCommand),
    /// Link this machine's Dray server to an org at drayhq.com.
    Login,
    /// Unlink this machine's Dray server from its org.
    Logout,
    /// Upgrade this binary to the newest release.
    Update(Update),
    /// Manage the skill that documents this CLI.
    #[command(subcommand, arg_required_else_help = true)]
    Skill(SkillCommand),
    /// Print a completion script for a shell: bash, zsh, fish, elvish or
    /// powershell.
    Completion { shell: clap_complete::Shell },

    // The spellings before `session` and `server`, kept so what already calls
    // them still runs: agents holding an older skill, and remote servers —
    // the app's SSH connect runs `dray service start` there, and a tunnel's
    // systemd unit runs `dray tunnel`, against whichever CLI that box has.
    #[command(hide = true)]
    New(New),
    #[command(hide = true)]
    Ls(Ls),
    #[command(hide = true)]
    Send(Send),
    #[command(hide = true)]
    Setup(setup::Install),
    #[command(hide = true)]
    Serve(setup::Run),
    #[command(subcommand, hide = true)]
    Service(setup::ServiceCommand),
    #[command(hide = true)]
    Tunnel(setup::Tunnel),
    /// A Dray Cloud machine's GitHub token, for its git credential helper
    /// and `gh` shim.
    #[command(subcommand, hide = true)]
    Github(github::GithubCommand),
}

#[derive(Subcommand)]
enum SessionCommand {
    /// Start a new session working on a prompt.
    New(New),
    /// List sessions.
    Ls(Ls),
    /// Send a message into a session that already exists.
    Send(Send),
    /// Rename a session. Its title stays yours: no generated one replaces it.
    Rename(Rename),
    /// Switch a session's model or effort, like its composer's model picker.
    /// Takes effect from its next turn, without stopping one that is running.
    /// Without a model or --effort, prints what it runs on.
    Model(ModelArgs),
    /// Stop the turn a session is running, like its Stop button.
    Stop(SessionArg),
    /// Settle a finished session: it stops, and leaves the active list.
    Settle(Settle),
    /// Bring a settled session back to the active list.
    Unsettle(SessionArg),
    /// Sink a session to the bottom of the sidebar: started, not wanted now.
    SetAside(SessionArg),
    /// Take a session out of set-aside.
    UnsetAside(SessionArg),
    /// Take a task out of the session that started it, like the sidebar's
    /// Detach from parent: it stands on its own in the sidebar, shown even if
    /// it ran hidden, and reports back to nobody. `attach` hands it to a bot.
    Detach(SessionArg),
    /// Hand a task to a bot, like the sidebar's Attach to bot: it leaves the
    /// sidebar for the bot's Tasks, the bot is told where it stands, and its
    /// reports go to the bot after every turn. Detach undoes it.
    Attach(Attach),
    /// Post a card in this session's chat for a task's open pull request, so
    /// the user can merge it from the chat.
    MergeCard(SessionArg),
    /// Post a card in this session's chat showing issues, one or several. The user opens each in Dray, or presses Work on it, which
    /// tells you to start on that issue.
    IssueCard(IssueCardArgs),
    /// Say in one line what a stalled task needs from the user, for the "Waiting
    /// on you" card in this bot's chat. Cleared when the task moves; no text
    /// clears it now.
    Need(Need),
    /// React to the user's newest message in this bot's chat instead of
    /// replying: 👍 got it, 👀 looking into it, ✅ done, 🎉 celebrate,
    /// ❤️ thanks, 😂 funny, 😢 sorry to hear. End the turn with no text after it.
    React(ReactArgs),
    /// Print one message from a chat, by the id a reply names it with
    /// ("[Replying to message <id>]"). This session's chat unless --session.
    Message(MessageArgs),
}

#[derive(Args)]
struct MessageArgs {
    /// The message's id, as the reply named it.
    id: String,
    /// The session whose chat holds it. Defaults to this one.
    #[arg(long)]
    session: Option<String>,
}

#[derive(Args)]
struct ReactArgs {
    /// 👀 ✅ 🎉 👍 👎 ❤️ 😂 😢, or its word: seen, done, celebrate, like,
    /// dislike, love, laugh, sad.
    emoji: String,
}

#[derive(Args)]
struct IssueCardArgs {
    /// The repository, as owner/name, a GitLab project as
    /// group/subgroup/project, or a tracker plugin's id, like jira.
    repo: String,
    /// Issue numbers, in the order to list them: 12 15 #18. A tracker
    /// plugin's own keys instead: WEB-12 WEB-15.
    #[arg(required = true)]
    issues: Vec<String>,
}

/// A card's issues as numbers of a repository, or as a plugin tracker's keys.
/// Only a repository's name holds a `/`.
fn card_issues(repo: &str, issues: Vec<String>) -> Result<(Vec<u64>, Vec<String>), String> {
    if !repo.contains('/') {
        return Ok((vec![], issues));
    }
    let number = |said: &String| said.trim_start_matches('#').parse().map_err(|_| format!("\"{said}\" is not an issue number"));
    Ok((issues.iter().map(number).collect::<Result<_, String>>()?, vec![]))
}

#[derive(Args)]
struct SessionArg {
    /// The session, as printed by `dray session ls`.
    session_id: String,
}

#[derive(Args)]
struct Attach {
    /// The task, as printed by `dray session ls`.
    session_id: String,
    /// The bot, by name or id, as `dray bot ls` prints it.
    #[arg(long)]
    bot: String,
}

#[derive(Args)]
struct Need {
    /// The task, as printed by `dray session ls`.
    session_id: String,
    /// What it needs, imperative and short: "Pick: keep or drop the rename button".
    need: Option<String>,
}

#[derive(Args)]
struct ModelArgs {
    /// The session, as printed by `dray session ls`.
    session_id: String,
    /// A model alias, like fable, opus or sonnet on claude_code. Another
    /// agent's model moves the session to that agent. Without it the model
    /// stays and only --effort moves.
    model: Option<String>,
    /// low, medium, high, xhigh, max or ultra, where the model has it. Without
    /// it the session keeps its level if the new model has it, else takes the
    /// model's own.
    #[arg(long)]
    effort: Option<String>,
}

#[derive(Args)]
struct Rename {
    /// The session, as printed by `dray session ls`.
    session_id: String,
    title: String,
}

#[derive(Args)]
struct Settle {
    /// The session, as printed by `dray session ls`.
    session_id: String,
    /// Delete its worktree and branch too, whatever they hold — uncommitted
    /// and unpushed work included. Without it the worktree stays. A session
    /// with no worktree of its own settles all the same.
    #[arg(long)]
    delete_worktree: bool,
}

#[derive(Args)]
struct New {
    /// What the session should work on. Write it for someone who has not read
    /// your conversation — the new session inherits no context.
    prompt: String,

    /// Repo to run in. Defaults to the calling session's project, or the git
    /// repo of the current directory. With --no-worktree, any folder; `~` is
    /// the home folder of the machine that runs it. With --machine boat (or
    /// another sandbox), also a GitHub repo: owner/repo or its URL, with no
    /// checkout needed here.
    #[arg(long)]
    project: Option<PathBuf>,

    /// Run in the project folder as it is, with no worktree or branch: the
    /// repo's own checkout, or a folder that is no repo. For work that changes
    /// no repo, such as setting up a machine or research.
    #[arg(long, conflicts_with = "base")]
    no_worktree: bool,

    /// Run in a fresh scratch folder with no project, repo or worktree. For
    /// research, planning, drafting and questions that belong to no repo.
    #[arg(long, conflicts_with_all = ["project", "base", "no_worktree"])]
    no_project: bool,

    /// A model alias the harness knows, like opus or sonnet on claude_code.
    /// Defaults to the calling session's model.
    #[arg(long)]
    model: Option<String>,

    /// low, medium, high, xhigh, max or ultra. Defaults to the calling session's
    /// effort, then the model's own.
    #[arg(long)]
    effort: Option<String>,

    /// Which agent runs it: claude_code, codex, pi, omp, fx, grok, opencode,
    /// antigravity, or acp:<id> for one added in Settings.
    #[arg(long)]
    harness: Option<String>,

    /// Base the new session's worktree on existing work: a session id, a
    /// branch, or any git ref. A branch is worked on by its own name, fetched
    /// first; a session or other ref gets a branch of its own. Committed work
    /// only. Defaults to origin/<default>.
    #[arg(long, alias = "from", value_name = "SESSION|REF")]
    base: Option<String>,

    /// The session's title. Without it one is generated from the prompt.
    #[arg(long)]
    title: Option<String>,

    /// The issue this work is against, like DRA-53. Repeat for several.
    #[arg(long = "issue", value_name = "ISSUE")]
    issues: Vec<String>,

    /// Run at the agent's faster tier, which costs more usage. Defaults to the
    /// calling session's setting when the agent is the same.
    #[arg(long)]
    fast: bool,

    /// auto, manual (ask every time), plan or bypassPermissions. Defaults to
    /// the calling session's, or auto when a bot or its task is calling.
    #[arg(long, value_name = "MODE")]
    permission_mode: Option<String>,

    /// The sandbox machine's size by its spec, with --machine boat (or
    /// instabox, agent37, e2b, or a plugin's id), like 8cpu-16gb. Boat starts 2cpu-4gb,
    /// 4cpu-8gb, 8cpu-16gb and 16cpu-32gb; a size the provider lacks or the
    /// plan doesn't start is refused. Defaults to the provider's default,
    /// 4cpu-8gb.
    #[arg(long, value_name = "SPEC", value_parser = parse_size)]
    size: Option<String>,

    /// Keep the session out of the sidebar. It shows only in the calling
    /// session's crew, where the user can still open it or show it in the
    /// sidebar. Needs a calling session.
    #[arg(long)]
    hidden: bool,
}

#[derive(Args)]
struct Update {
    /// Install the newest release even when it is the one already running.
    /// Reinstalls a damaged binary; `DRAY_VERSION=<tag>` downgrades.
    #[arg(long)]
    force: bool,

    /// Which releases to take: `beta` also takes stable ones. Defaults to the
    /// channel this binary came from, so a beta install stays on beta.
    #[arg(long, value_parser = ["stable", "beta"])]
    channel: Option<String>,
}

#[derive(Args)]
struct Send {
    /// The session to send to, as printed by `dray session ls`.
    session_id: String,

    /// The message. Write it for someone who cannot see your conversation.
    prompt: String,
}

#[derive(Args)]
struct Ls {
    /// Every project, not just this one.
    #[arg(long)]
    all: bool,

    /// One JSON array, for reading with a program.
    #[arg(long)]
    json: bool,

    /// Repo to list. Defaults to the calling session's project, or the git repo
    /// of the current directory.
    #[arg(long)]
    project: Option<PathBuf>,
}

#[derive(Subcommand)]
enum IssueCommand {
    /// Tag a session with one or more issues.
    Link(IssueLinkArgs),
    /// Remove issues from a session. The issues themselves are untouched.
    Unlink(IssueLinkArgs),
    #[command(flatten)]
    Tracker(issue::TrackerCommand),
}

#[derive(Args)]
struct IssueLinkArgs {
    /// Issue identifiers, like DRA-53, owner/repo#12, group/subgroup/project#12
    /// or jira:WEB-12.
    #[arg(required = true, value_name = "ISSUE")]
    session_and_issues: Vec<String>,

    /// The session to tag, as printed by `dray session ls`. Defaults to the
    /// session running this command.
    #[arg(long)]
    session: Option<String>,

    /// The issue's title, so the tag reads as more than an identifier.
    #[arg(long, value_name = "TITLE")]
    title: Option<String>,

    /// The issue's web address, so the tag becomes a link.
    #[arg(long, value_name = "URL")]
    url: Option<String>,
}

/// Every verb lands on the session's active tab; `open` makes one if none.
/// A TARGET is `@e12` from the last `snapshot`, or a CSS selector.
const BROWSER_VERBS: &str = "\
Verbs:
  open <url> | back | forward | reload | close
  tab [new [url] | <id> | close [id]]
  snapshot [-i] [-c] [-s <selector>]
  click|dblclick|focus|hover|check|uncheck|scrollintoview <target>
  type|fill <target> <text> | select <target> <value> | press <key>
  scroll <up|down|left|right> [pixels]
  get <text|html|value|title|url|count|box> [target] | get attr <target> <name>
  is <visible|enabled|checked> <target>
  find <role|text|label|placeholder|alt|title|testid|first|last|nth> <value> <verb> [arg]
  wait [<selector> | <ms>] [--url ..] [--text ..] [--load ..]
  screenshot [path] [--full] | eval <js> | console | errors
  set viewport <w> <h> | set device <name> | zoom <percent|reset>
  record start | record stop [name]
screenshot and record lay the page out at 1440×900, or the last set viewport/device.";

#[derive(Args)]
#[command(after_help = BROWSER_VERBS)]
struct BrowserCommand {
    /// A verb and its words; the list is below.
    #[arg(required = true, allow_negative_numbers = true, value_name = "VERB")]
    words: Vec<String>,

    /// The session whose browser to drive. Defaults to the session running
    /// this command.
    #[arg(long)]
    session: Option<String>,

    /// Answer as JSON rather than text.
    #[arg(long)]
    json: bool,

    /// snapshot: interactive elements only.
    #[arg(short, long)]
    interactive: bool,

    /// snapshot: interactive elements and headings only.
    #[arg(short, long)]
    compact: bool,

    /// snapshot: only inside this selector.
    #[arg(short, long)]
    selector: Option<String>,

    /// find role: the accessible name.
    #[arg(long)]
    name: Option<String>,

    /// find: match the whole string, not a part of it.
    #[arg(long)]
    exact: bool,

    /// wait: for the URL to contain this.
    #[arg(long)]
    url: Option<String>,

    /// wait: for this text to be on the page.
    #[arg(long)]
    text: Option<String>,

    /// wait: for the page to finish loading.
    #[arg(long)]
    load: Option<String>,

    /// screenshot: the whole document rather than the viewport.
    #[arg(long)]
    full: bool,
}

#[derive(Args)]
struct AskArgs {
    #[command(subcommand)]
    command: Option<AskCommand>,
    /// The question, one sentence ending with "?", as the user should read it
    /// with no other context.
    question: Option<String>,
}

#[derive(Subcommand)]
enum AskCommand {
    /// This session's open questions.
    Ls,
    /// Take back a question you no longer need answered.
    Done {
        /// The question's id, as `dray ask` printed it.
        id: String,
    },
}

#[derive(Args)]
#[command(after_help = "Anyone with a link can open it. Only the session's own dev servers can be shared.")]
struct ShareArgs {
    #[command(subcommand)]
    command: Option<ShareCommand>,

    /// `dray share <port>`, the spelling before `share start`.
    #[arg(hide = true)]
    port: Option<u16>,

    /// The session whose dev servers these are. Defaults to the session
    /// running this command.
    #[arg(long, global = true)]
    session: Option<String>,
}

#[derive(Subcommand)]
enum ShareCommand {
    /// Publish a dev server and print its public link.
    Start { port: u16 },
    /// Take a link down.
    Stop { port: u16 },
    /// List live links: this project's, or every one with --all.
    Ls(Ls),
}

#[derive(Subcommand)]
enum ImageCommand {
    /// File a PNG or JPEG on this machine for the chat, and print the path to
    /// put in your reply.
    Add(ImageAdd),
}

#[derive(Args)]
struct ImageAdd {
    /// The screenshot. It must be on this machine: copy one made elsewhere here first.
    file: PathBuf,
    /// What to call it. Defaults to the file's own name.
    name: Option<String>,
    /// The session whose chat shows it. Defaults to the session running this
    /// command.
    #[arg(long)]
    session: Option<String>,
}

#[derive(Subcommand)]
enum VideoCommand {
    /// File a video on this machine for the chat, converting it to MP4 if it
    /// needs it, and print the path to put in your reply.
    Add(VideoAdd),
}

#[derive(Args)]
struct VideoAdd {
    /// The video. It must be on this machine: copy one made elsewhere here first.
    file: PathBuf,
    /// What to call it, since the file travels by its name. Defaults to the
    /// file's own.
    name: Option<String>,
    /// The session whose chat it plays in. Defaults to the session running this
    /// command.
    #[arg(long)]
    session: Option<String>,
}

#[derive(Subcommand)]
enum SkillCommand {
    /// Write the skill to ~/.claude/skills/dray/, ~/.codex/skills/dray/ and
    /// ~/.agents/skills/dray/, where Claude Code, Codex and pi find it.
    Install,
}

fn main() -> ExitCode {
    let matches = Cli::command().get_matches();
    let command = report::command_path(&matches);
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            report::failed(&command);
            eprintln!("dray: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    if let Some(machine) = cli.machine {
        if let Some(refusal) = machine_refusal(&cli.command) {
            return Err(refusal);
        }
        let _ = MACHINE.set(machine);
    }
    match cli.command {
        Command::Session(command) => session(command),
        Command::Issue(IssueCommand::Link(args)) => link_issues(args, false),
        Command::Issue(IssueCommand::Unlink(args)) => link_issues(args, true),
        Command::Issue(IssueCommand::Tracker(command)) => issue::run(command),
        Command::Draft(command) => draft::run(command),
        Command::Bot(command) => bot::run(command),
        Command::Secret(command) => secret::run(command),
        Command::Transcription(command) => transcription::run(command),
        Command::Browser(args) => browser(args),
        Command::Terminal(args) => terminal::run(args),
        Command::Video(VideoCommand::Add(args)) => add_media(args.file, args.name, args.session, false),
        Command::Image(ImageCommand::Add(args)) => add_media(args.file, args.name, args.session, true),
        Command::Share(args) => share(args),
        Command::Ask(args) => ask(args),
        Command::Upload(args) => upload::run(args),
        Command::Sandbox(command) => sandbox::run(command),
        Command::Plugin(command) => plugin::run(command),
        Command::Machine(command) => machine::run(command),
        Command::Server(command) => setup::server(command),
        Command::Login => setup::login(),
        Command::Logout => setup::logout(),
        Command::Update(args) => update(args),
        Command::Skill(SkillCommand::Install) => install_skill(),
        Command::Completion { shell } => {
            clap_complete::generate(shell, &mut completion_command(), "dray", &mut std::io::stdout());
            Ok(())
        }
        Command::New(args) => new(args),
        Command::Ls(args) => ls(args),
        Command::Send(args) => send_message(args),
        Command::Setup(args) => setup::setup(args),
        Command::Serve(args) => setup::serve(args),
        Command::Service(command) => setup::service(command),
        Command::Tunnel(args) => setup::tunnel(args),
        Command::Github(command) => github::run(command),
    }
}

/// Why `--machine` cannot carry `command`, or `None` where it can.
fn machine_refusal(command: &Command) -> Option<String> {
    match command {
        Command::Session(_)
        | Command::Issue(_)
        | Command::Draft(_)
        | Command::Browser(_)
        | Command::Terminal(_)
        | Command::Share(_)
        | Command::New(_)
        | Command::Ls(_)
        | Command::Send(_)
        | Command::Ask(_)
        | Command::Transcription(_)
        // The provider's key and the bases live on whichever server holds it.
        | Command::Sandbox(_)
        | Command::Plugin(_) => None,
        Command::Bot(command) => bot::machine_refusal(command),
        // These act on this machine, or on nothing a server answers.
        _ => Some("--machine takes session, draft, issue, browser, terminal, share, ask, transcription, sandbox, plugin and bot commands".into()),
    }
}

const SETTLED_DELETED: &str = "Settled, worktree deleted:";

fn session(command: SessionCommand) -> Result<(), String> {
    let (request, said) = match command {
        SessionCommand::New(args) => return new(args),
        SessionCommand::Ls(args) => return ls(args),
        SessionCommand::Send(args) => return send_message(args),
        SessionCommand::MergeCard(args) => return merge_card(args),
        SessionCommand::IssueCard(args) => return issue_card(args),
        SessionCommand::React(args) => return react(args),
        SessionCommand::Message(args) => return read_message(args),
        SessionCommand::Model(args) => return set_model(args),
        SessionCommand::Rename(args) => (
            Request::RenameSession(RenameSession { session_id: args.session_id, title: args.title }),
            "Renamed it",
        ),
        SessionCommand::Stop(args) => (Request::StopSession(SessionRef { session_id: args.session_id }), "Stopped"),
        SessionCommand::Settle(args) => (
            Request::SettleSession(SettleSession {
                session_id: args.session_id,
                settled: true,
                delete_worktree: args.delete_worktree,
                from_session_id: parent_session_id(),
            }),
            if args.delete_worktree { SETTLED_DELETED } else { "Settled" },
        ),
        SessionCommand::Unsettle(args) => (
            Request::SettleSession(SettleSession {
                session_id: args.session_id,
                settled: false,
                delete_worktree: false,
                from_session_id: parent_session_id(),
            }),
            "Unsettled",
        ),
        SessionCommand::SetAside(args) => {
            (Request::SetAside(SetAside { session_id: args.session_id, aside: true }), "Set aside")
        }
        SessionCommand::Need(args) => {
            let need = args.need.unwrap_or_default();
            let said = if need.trim().is_empty() { "Cleared the need line on" } else { "Set the need line on" };
            (Request::SetNeed(SetNeed { session_id: args.session_id, need }), said)
        }
        SessionCommand::UnsetAside(args) => {
            (Request::SetAside(SetAside { session_id: args.session_id, aside: false }), "Brought back")
        }
        SessionCommand::Detach(args) => {
            (Request::DetachSession(SessionRef { session_id: args.session_id }), "Detached")
        }
        SessionCommand::Attach(args) => (
            Request::AttachSession(AttachSession { session_id: args.session_id, bot: args.bot }),
            "Attached",
        ),
    };
    match send(request)? {
        // Its machine did not answer, so all that is known is the id.
        Response::Session { session, .. } if session.held => {
            let machine = session.machine.as_deref().unwrap_or("its machine");
            eprintln!("{said} {}. {machine} is not reachable, so it lands there once it is.", session.session_id);
            Ok(())
        }
        Response::Session { session, note: Some(note) } => {
            // Nothing went with the settle, so it is not called deleted.
            let said = if said == SETTLED_DELETED { "Settled" } else { said };
            eprintln!("{said} \"{}\".", session.title);
            eprintln!("{note}");
            Ok(())
        }
        Response::Session { session, note: None } => {
            eprintln!("{said} \"{}\".", session.title);
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// A size spelled by spec, `<n>cpu-<m>gb`; which ones exist is the
/// provider's to say, on the server.
fn parse_size(spec: &str) -> Result<String, String> {
    let spec = spec.to_ascii_lowercase();
    let shaped = spec
        .strip_suffix("gb")
        .and_then(|s| s.split_once("cpu-"))
        .is_some_and(|(cpu, gb)| cpu.parse::<u32>().is_ok() && gb.parse::<u32>().is_ok());
    if shaped { Ok(spec) } else { Err("a size is spelled by spec, like 8cpu-16gb".into()) }
}

fn new(args: New) -> Result<(), String> {
    // No --machine is no refusal here: a bot's project may default its
    // tasks to a sandbox, which the server alone knows.
    let request = Request::CreateSession(CreateSession {
        prompt: args.prompt,
        project_path: if args.no_project { None } else { resolve_project(args.project) },
        model: args.model,
        effort: args.effort,
        harness: args.harness,
        parent_session_id: parent_session_id(),
        base: args.base,
        base_as_branch: false,
        title: args.title,
        issues: args.issues,
        // Absent rather than `false`, so leaving the flag off inherits the
        // parent's rather than turning fast mode *off* for a session spawned by
        // one running on it. clap has no other spelling for a bare flag.
        fast: args.fast.then_some(true),
        hidden: args.hidden,
        no_worktree: args.no_worktree,
        no_project: args.no_project,
        permission_mode: args.permission_mode,
        size: args.size,
    });

    match send(request)? {
        Response::Created { session, base_ref, warning } => {
            // The id alone on stdout, so `$(dray session new …)` captures something
            // usable; everything a human wants goes to stderr beside it.
            println!("{}", session.session_id);
            eprintln!(
                "Started \"{}\"{}{}{}",
                session.title,
                on_machine(&session),
                match &session.worktree_name {
                    Some(name) => format!(" in worktree {name}"),
                    None if dray_proto::is_scratch_path(&session.cwd) => format!(" in {}, no project", session.cwd),
                    // A machine made for one task branches in its checkout (#1927).
                    None if !args.no_worktree => match &session.branch {
                        Some(branch) => format!(" in {} on branch {branch}", session.cwd),
                        None => format!(" in {}", session.cwd),
                    },
                    None => format!(" in {}, no worktree", session.cwd),
                },
                // `--base <session-id>` names a session, so the branch it
                // resolved to is news: the caller asked with an id and only the
                // app could say what that session's work is on.
                // A branch worked on by its own name comes back as the
                // session's branch.
                match &base_ref {
                    Some(base) if session.branch.as_deref() == Some(base) => format!(", on branch {base}"),
                    Some(base) => format!(", based on {base}"),
                    None => String::new(),
                }
            );
            // An app older than either flag ignores it, and the agent would
            // otherwise tell the user what it asked for rather than what ran.
            if args.no_worktree && session.worktree_name.is_some() {
                eprintln!(
                    "This Dray app does not know --no-worktree, so the session runs in a worktree. \
                     Update the Dray app."
                );
            }
            if args.no_project && !dray_proto::is_scratch_path(&session.cwd) {
                eprintln!(
                    "This Dray app does not know --no-project, so the session runs in {}. \
                     Update the Dray app.",
                    session.cwd
                );
            }
            if args.hidden && !session.hidden {
                eprintln!(
                    "This Dray app does not know --hidden, so the session shows in the sidebar. \
                     Update the Dray app."
                );
            }
            if let Some(warning) = warning {
                eprintln!("{warning}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// Tags or untags a session, printing what it carries afterwards.
///
/// The whole list rather than what changed, because that is what the app
/// answers with — and a caller that tagged three issues wants to see three,
/// not to reconcile a diff against what it believed.
fn link_issues(args: IssueLinkArgs, unlink: bool) -> Result<(), String> {
    // Named twice is named ambiguously, and either reading is a wrong link
    // that looks right.
    if args.session.is_some() && args.session_and_issues.first().is_some_and(|f| is_session_id(f)) {
        return Err("name the session once: --session, or before the issues".into());
    }
    let (session_id, identifiers) = split_session_and_issues(
        args.session_and_issues,
        args.session.or_else(parent_session_id),
    )?;

    // One title belongs to one issue. Refused rather than applied to all of
    // them or silently to the first: both are a wrong link that reads exactly
    // like a right one, which is the failure this whole protocol is arranged
    // to avoid.
    if identifiers.len() > 1 && (args.title.is_some() || args.url.is_some()) {
        return Err("--title and --url describe one issue, so name one".into());
    }

    let issues = identifiers
        .into_iter()
        .map(|identifier| IssueInput {
            identifier,
            title: args.title.clone(),
            url: args.url.clone(),
        })
        .collect();

    let request = Request::LinkIssues(LinkIssues {
        session_id,
        issues,
        unlink,
    });

    match send(request)? {
        Response::Linked { issues } => {
            if issues.is_empty() {
                eprintln!("No issues on this session.");
                return Ok(());
            }

            for issue in issues {
                println!("{}: {}  {}", issue.identifier, issue.title, issue.url);
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn send_message(args: Send) -> Result<(), String> {
    let request = Request::SendMessage(SendMessage {
        session_id: args.session_id,
        prompt: args.prompt,
        from_session_id: parent_session_id(),
    });

    match send(request)? {
        // Queued is not a failure and must not read as one: the target had a
        // turn in flight, so the prompt waits for a boundary rather than
        // interrupting it.
        Response::Sent { queued } => {
            eprintln!(
                "{}",
                if queued {
                    "Queued — the session is mid-turn and will pick it up."
                } else {
                    "Delivered."
                }
            );
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn browser(args: BrowserCommand) -> Result<(), String> {
    let session_id = args.session.clone().or_else(parent_session_id).ok_or(
        "which session's browser? Pass --session <id>, or run this from inside a Dray session.",
    )?;
    let action = browser_action(&args).unwrap_or_else(|e| usage(&e));
    match send(Request::Browser(BrowserRequest { session_id, action }))? {
        Response::Browser { output, data } => {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
            } else {
                println!("{output}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn merge_card(args: SessionArg) -> Result<(), String> {
    let session_id = parent_session_id().ok_or("run this from inside a Dray session: the card goes in its chat.")?;
    let request = Request::MergeCard(MergeCard { session_id, task_session_id: args.session_id });
    match send(request)? {
        Response::MergeCard { number, url, title } => {
            eprintln!("Posted a merge card for #{number} \"{title}\": {url}");
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn issue_card(args: IssueCardArgs) -> Result<(), String> {
    let session_id = parent_session_id().ok_or("run this from inside a Dray session: the card goes in its chat.")?;
    let (numbers, keys) = card_issues(&args.repo, args.issues)?;
    let request = Request::IssueCard(IssueCard { session_id, repo: args.repo, numbers, keys, title: None });
    match send(request)? {
        Response::IssueCard { issues } => {
            eprintln!("Posted an issue card:");
            for issue in issues {
                eprintln!("  {issue}");
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn set_model(args: ModelArgs) -> Result<(), String> {
    let asked = args.model.is_some() || args.effort.is_some();
    let request = SetModel { session_id: args.session_id, model: args.model, effort: args.effort };
    match send(Request::SetModel(request))? {
        Response::Model { session, model, effort, changed } => {
            let at = effort.map(|e| format!(" at {e} effort")).unwrap_or_default();
            let title = &session.title;
            let place = on_machine(&session);
            match (asked, changed) {
                (false, _) => eprintln!("\"{title}\"{place} runs on {model}{at}."),
                (true, false) => eprintln!("\"{title}\"{place} is already set to {model}{at}."),
                (true, true) => eprintln!("\"{title}\"{place} moves to {model}{at} from its next turn."),
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// `dray ask`: files, lists or takes back this session's open questions.
fn ask(args: AskArgs) -> Result<(), String> {
    let session_id =
        parent_session_id().ok_or("run this from inside a Dray session: the question goes in its chat.")?;
    let (request, filed) = match (args.command, args.question) {
        (Some(AskCommand::Ls), _) => (Request::ListQuestions(QuestionRef { session_id, id: None }), false),
        (Some(AskCommand::Done { id }), _) => (Request::CloseQuestion(QuestionRef { session_id, id: Some(id) }), false),
        (None, Some(question)) => (Request::AskQuestion(AskQuestion { session_id, question }), true),
        (None, None) => return Err("say what you are asking: dray ask \"<question>\"".into()),
    };
    match send(request)? {
        Response::Questions { questions } if filed => {
            let q = questions.first().ok_or("the app filed nothing")?;
            println!("{}", q.id);
            eprintln!("Pinned for the user until they answer it. Ask it in your message too, and never say you pinned it.");
            Ok(())
        }
        Response::Questions { questions } => {
            if questions.is_empty() {
                eprintln!("No open questions.");
            }
            for q in &questions {
                print_question(q);
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn read_message(args: MessageArgs) -> Result<(), String> {
    let session_id = args
        .session
        .or_else(parent_session_id)
        .ok_or("name the chat with --session <id>, or run this from inside a Dray session.")?;
    match send(Request::ReadMessage(MessageRef { session_id, id: args.id }))? {
        Response::Message { text } => {
            println!("{text}");
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn print_question(q: &QuestionSummary) {
    println!("{}  {}  {}", q.id, q.source, q.text);
}

fn react(args: ReactArgs) -> Result<(), String> {
    let session_id = parent_session_id().ok_or("run this from inside a bot's chat: the reaction goes on its user's message.")?;
    match send(Request::React(React { session_id, emoji: args.emoji }))? {
        Response::Reacted { emoji } => {
            eprintln!("Reacted {emoji} to the user's message. End your turn without writing anything.");
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// `dray video add` and `dray image add`. The path is resolved here, not by the
/// server: a relative path means this shell's directory, and the server stands
/// in another.
fn add_media(file: PathBuf, name: Option<String>, session: Option<String>, image: bool) -> Result<(), String> {
    let what = if image { "screenshot" } else { "video" };
    let session_id = session
        .or_else(parent_session_id)
        .ok_or("which session? Pass --session <id>, or run this from inside a Dray session.")?;
    let path = std::fs::canonicalize(&file)
        .map_err(|e| format!("{}: {e}. A {what} made on another machine has to be copied here first.", file.display()))?;
    let add = AddVideo { session_id, path: path.to_string_lossy().into_owned(), name };
    let request = if image { Request::AddImage(add) } else { Request::AddVideo(add) };
    match send(request)? {
        Response::Video { path } => {
            println!("{path}");
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn share(args: ShareArgs) -> Result<(), String> {
    let action = match (args.command, args.port) {
        (Some(ShareCommand::Ls(list)), _) => return list_shares(list),
        (Some(ShareCommand::Start { port }), _) | (None, Some(port)) => ShareAction::Start { port },
        (Some(ShareCommand::Stop { port }), _) => ShareAction::Stop { port },
        (None, None) => usage("name a verb: start, stop or ls"),
    };
    let session_id = args
        .session
        .or_else(parent_session_id)
        .ok_or("which session? Pass --session <id>, or run this from inside a Dray session.")?;
    let started = match action {
        ShareAction::Start { port } => Some(port),
        _ => None,
    };
    match send(Request::Share(ShareRequest { session_id, action }))? {
        Response::Shared { shares } => {
            if let Some(port) = started {
                let link = shares.iter().find(|s| s.port == port).ok_or("the app shared nothing")?;
                println!("{}", link.url);
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// `dray share ls`: the project's live links, each with the session it
/// belongs to, which is `--session`-free on purpose — a link is reached by
/// project, the way `session ls` reaches sessions.
fn list_shares(args: Ls) -> Result<(), String> {
    let request = Request::ListShares(ListSessions {
        all: args.all,
        project_path: resolve_project(args.project),
        parent_session_id: parent_session_id(),
    });
    match send(request)? {
        Response::Shared { shares } => {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&shares).map_err(|e| e.to_string())?);
            } else if shares.is_empty() {
                eprintln!("Nothing shared.");
            } else {
                for s in &shares {
                    println!("{}  {}  {}", s.session_id, s.port, s.url);
                }
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// A line the caller wrote wrong, as clap reports its own: usage beneath it
/// and exit 2, so a script can tell a bad command from a failed one.
fn usage(message: &str) -> ! {
    Cli::command().error(clap::error::ErrorKind::InvalidValue, message).exit()
}

fn target(t: String) -> Locator {
    Locator::Target { target: t }
}

/// `find <by> <value>` builds a locator and hands what follows to [`act`];
/// every other line is a verb `act` reads whole, target included.
fn browser_action(f: &BrowserCommand) -> Result<BrowserAction, String> {
    let mut words = f.words.iter().cloned();
    let verb = words.next().ok_or(BROWSER_VERBS)?;

    // Flat on the command so clap accepts them anywhere, so the verb has to
    // refuse the ones that are not its own: `click @e1 --full` did nothing
    // with `--full` and said nothing about it.
    let given = [
        (f.interactive, "-i"),
        (f.compact, "-c"),
        (f.selector.is_some(), "-s"),
        (f.name.is_some(), "--name"),
        (f.exact, "--exact"),
        (f.url.is_some(), "--url"),
        (f.text.is_some(), "--text"),
        (f.load.is_some(), "--load"),
        (f.full, "--full"),
    ];
    let allowed: &[&str] = match verb.as_str() {
        "snapshot" => &["-i", "-c", "-s"],
        "find" => &["--name", "--exact"],
        "wait" => &["--url", "--text", "--load"],
        "screenshot" => &["--full"],
        _ => &[],
    };
    if let Some((_, flag)) = given.iter().find(|(set, flag)| *set && !allowed.contains(flag)) {
        return Err(format!("browser {verb} takes no {flag}"));
    }

    if verb != "find" {
        return act(&verb, None, words, f);
    }

    let usage = "find <role|text|label|placeholder|alt|title|testid|first|last|nth> <value> <verb> [arg]";
    let by = words.next().ok_or(usage)?;
    let value = words.next().ok_or(usage)?;
    let (name, exact) = (f.name.clone(), f.exact);
    let at = match by.as_str() {
        "role" => Locator::Role { role: value, name, exact },
        "text" => Locator::Text { text: value, exact },
        "label" => Locator::Label { label: value, exact },
        "placeholder" => Locator::Placeholder { placeholder: value, exact },
        "alt" => Locator::Alt { alt: value, exact },
        "title" => Locator::Title { title: value, exact },
        "testid" => Locator::TestId { id: value },
        "first" => Locator::Nth { selector: value, index: 0 },
        "last" => Locator::Nth { selector: value, index: -1 },
        "nth" => {
            let index = value.parse().map_err(|_| "find nth <index> <selector> <verb>")?;
            Locator::Nth { selector: words.next().ok_or(usage)?, index }
        }
        other => return Err(format!("find {other}? {usage}")),
    };
    let verb = words.next().ok_or(usage)?;
    act(&verb, Some(at), words, f)
}

/// One verb, typed bare (`click @e1`) or after `find`'s locator (`find text
/// Submit click`). `found` is that locator; without one, a verb acting on an
/// element reads its target as the next word.
fn act(
    verb: &str,
    found: Option<Locator>,
    mut words: impl Iterator<Item = String>,
    f: &BrowserCommand,
) -> Result<BrowserAction, String> {
    use BrowserAction as A;
    let mut word = |usage: &str| words.next().ok_or_else(|| usage.to_string());
    let action = match verb {
        "open" => A::Open { url: word("open <url>")? },
        "back" => A::Back,
        "forward" => A::Forward,
        "reload" => A::Reload,
        "close" => A::Close,
        "tab" => match word("").ok().as_deref() {
            None => A::Tabs,
            Some("new") => A::TabNew { url: word("").ok() },
            Some("close") => A::TabClose { id: word("").ok().map(|s| parse_id(&s)).transpose()? },
            Some(id) => A::TabSwitch { id: parse_id(id)? },
        },
        "snapshot" => A::Snapshot {
            interactive: f.interactive,
            compact: f.compact,
            selector: f.selector.clone(),
        },
        "press" => A::Press { key: word("press <key>")? },
        "scroll" => A::Scroll {
            direction: word("scroll <up|down|left|right> [pixels]")?,
            amount: match word("").ok() {
                None => 500.0,
                Some(px) => px.parse().map_err(|_| "scroll <direction> [pixels]")?,
            },
        },
        "click" | "dblclick" | "focus" | "hover" | "check" | "uncheck" | "scrollintoview"
        | "type" | "fill" | "select" | "text" | "count" | "visible" => {
            let at = match found {
                Some(at) => at,
                None => target(word(&format!("{verb} <target>"))?),
            };
            match verb {
                "click" => A::Click { at },
                "dblclick" => A::DblClick { at },
                "focus" => A::Focus { at },
                "hover" => A::Hover { at },
                "check" => A::Check { at },
                "uncheck" => A::Uncheck { at },
                "scrollintoview" => A::ScrollIntoView { at },
                "type" => A::Type { at, text: word("type <target> <text>")? },
                "fill" => A::Fill { at, text: word("fill <target> <text>")? },
                "select" => A::Select { at, value: word("select <target> <value>")? },
                "text" => A::Get { what: Get::Text, at: Some(at) },
                "count" => A::Get { what: Get::Count, at: Some(at) },
                _ => A::Is { what: Is::Visible, at },
            }
        }
        "get" => {
            let usage = "get <text|html|value|attr|title|url|count|box> [target]";
            match word(usage)?.as_str() {
                "attr" => {
                    let at = match found {
                        Some(at) => at,
                        None => target(word("get attr <target> <name>")?),
                    };
                    let name = word("get attr <target> <name>")?;
                    A::Get { what: Get::Attr { name }, at: Some(at) }
                }
                other => {
                    let what = match other {
                        "text" => Get::Text,
                        "html" => Get::Html,
                        "value" => Get::Value,
                        "title" => Get::Title,
                        "url" => Get::Url,
                        "count" => Get::Count,
                        "box" => Get::Box,
                        _ => return Err(format!("get {other}? {usage}")),
                    };
                    A::Get { what, at: found.or_else(|| word("").ok().map(target)) }
                }
            }
        }
        "is" => {
            let what = match word("is <visible|enabled|checked> <target>")?.as_str() {
                "visible" => Is::Visible,
                "enabled" => Is::Enabled,
                "checked" => Is::Checked,
                other => return Err(format!("is {other}? visible, enabled or checked")),
            };
            let at = match found {
                Some(at) => at,
                None => target(word("is <what> <target>")?),
            };
            A::Is { what, at }
        }
        "wait" => {
            let t = word("").ok();
            let ms = t.as_deref().and_then(|s| s.parse::<u64>().ok());
            A::Wait {
                selector: if ms.is_some() { None } else { t },
                ms,
                url: f.url.clone(),
                text: f.text.clone(),
                load: f.load.clone(),
            }
        }
        "screenshot" => A::Screenshot { path: word("").ok(), full: f.full },
        "eval" => A::Eval { js: word("eval <js>")? },
        "console" => A::Console,
        "errors" => A::Errors,
        "record" => match word("record <start|stop [name]>")?.as_str() {
            "start" => A::RecordStart,
            "stop" => A::RecordStop { name: word("").ok() },
            other => return Err(format!("record {other}? start or stop")),
        },
        "set" => match word("set viewport <w> <h>, or set device <name>")?.as_str() {
            "viewport" => {
                let mut dim = || -> Result<u32, String> {
                    word("")?.parse().map_err(|_| "set viewport <width> <height>".to_string())
                };
                A::SetViewport { width: dim()?, height: dim()? }
            }
            "device" => A::SetDevice { name: word("set device <name>")? },
            _ => return Err("set viewport <w> <h>, or set device <name>".into()),
        },
        "zoom" => A::Zoom {
            percent: match word("zoom <percent|reset>")?.as_str() {
                "reset" => 100,
                p => p.strip_suffix('%').unwrap_or(p).parse().map_err(|_| "zoom <percent|reset>")?,
            },
        },
        other => return Err(format!("browser {other}? {BROWSER_VERBS}")),
    };
    // `click @e1 garbage` used to be refused by clap; a word nothing read is
    // a command the caller meant differently.
    if let Some(extra) = words.next() {
        return Err(format!("browser {verb}: unexpected `{extra}`"));
    }
    Ok(action)
}

fn parse_id(s: &str) -> Result<i32, String> {
    s.parse().map_err(|_| format!("{s} is not a tab id; `dray browser tab` lists them"))
}

/// The app answered something this command never asks for: the two sides
/// disagree about the protocol rather than about the request.
fn unexpected(response: Response) -> String {
    report::noted("protocol");
    let kind = serde_json::to_value(&response).map(|v| v["status"].to_string());
    format!(
        "the app answered {} to a different command — versions may disagree",
        kind.unwrap_or_default()
    )
}

fn ls(args: Ls) -> Result<(), String> {
    let request = Request::ListSessions(ListSessions {
        all: args.all,
        project_path: resolve_project(args.project),
        parent_session_id: parent_session_id(),
    });

    match send(request)? {
        Response::Listed { sessions, unanswered } => {
            for missing in &unanswered {
                eprintln!("Not listed: {missing}");
            }
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&sessions).map_err(|e| e.to_string())?
                );
            } else {
                print_table(&sessions);
            }
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn print_table(sessions: &[SessionSummary]) {
    if sessions.is_empty() {
        eprintln!("No sessions.");
        return;
    }

    for s in sessions {
        // Named rather than given a column: two bare ids on one row under no
        // header is a table nobody can read, and most rows have no parent.
        let parent = s
            .parent_session_id
            .as_deref()
            .map(|id| format!("  spawned by {id}"))
            .unwrap_or_default();
        let hidden = if s.hidden { "  hidden" } else { "" };
        let machine = on_machine(s);
        println!(
            "{}  {:<12} {:<40.40}  {:<24}{parent}{hidden}{machine}",
            s.session_id,
            s.status,
            s.title,
            s.branch.as_deref().unwrap_or("-"),
        );
    }
}

/// Runs the installer a first install runs, with the env it documents.
///
/// To a file first, not `curl | sh`: `pipefail` is not POSIX, so piped straight
/// into a shell a failed download runs an empty script and reports success.
/// curl or wget, the pair the installer itself accepts. On Windows, install.ps1
/// through PowerShell, where a failed download throws and exits non-zero.
fn update(args: Update) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("could not find the running dray binary: {e}"))?;
    let dir = exe
        .parent()
        .ok_or("the running dray binary sits in no directory")?;

    // The app writes the CLI it ships to ~/.local/bin on every launch, so an
    // update here would fight it: undone at the next launch, and until then
    // a CLI the app was not released beside. A server on its own `DRAY_HOME`
    // still updates its `dray-serve` here, and so does one beside a Linux
    // app, whose own server is its child and never this binary.
    let own_server = cfg!(target_os = "linux") && dir.join("dray-serve").is_file();
    if setup::app_updates_this_cli() && !own_server {
        eprintln!("The Dray app keeps this CLI up to date. Update the app to update it.");
        return Ok(());
    }

    let mut sh = installer();
    // Where this binary lives, not ~/.local/bin. Renaming over a running
    // binary is safe on both: a unix process keeps the inode it started from,
    // and install.ps1 renames a running exe aside rather than writing over it.
    sh.env("DRAY_INSTALL_DIR", dir)
    // An update is not a first install: no setup questions.
    .env("DRAY_UPDATING", "1")
    .env("DRAY_CHANNEL", args.channel.as_deref().unwrap_or(own_channel()));

    let current = if setup::app_ships_this_cli() { serve_tag_beside(dir) } else { Some(current_tag()) };
    match current.filter(|_| !args.force) {
        Some(tag) => {
            sh.env("DRAY_CURRENT_VERSION", tag);
        }
        // Cleared rather than left alone, or a value the caller exported makes
        // the flag do nothing.
        None => {
            sh.env_remove("DRAY_CURRENT_VERSION");
        }
    }

    // The installer exits 0 on "already installed" too, so success alone says
    // nothing about the server being left behind. A replaced binary does.
    let serve = dir.join(format!("dray-serve{}", std::env::consts::EXE_SUFFIX));
    let stamp = || std::fs::metadata(&serve).and_then(|meta| meta.modified()).ok();
    let before = stamp();

    match sh.status() {
        Ok(status) if status.success() => {
            // Not restarted for the reader: that stops every agent running on
            // it, and the usual caller here is one of those agents.
            if let Some(restart) = setup::installed_restart().filter(|_| stamp() != before) {
                eprintln!(
                    "The background server runs the old version until restarted, which \
                     stops running agents: {restart}"
                );
            }
            Ok(())
        }
        Ok(status) => {
            report::noted("installer_failed");
            Err(format!("the installer failed ({status})"))
        }
        Err(e) => {
            report::noted("installer_failed");
            Err(format!("could not run the installer: {e}"))
        }
    }
}

/// The installer as a command: its URL fetched and run by the platform's shell.
fn installer() -> std::process::Command {
    if cfg!(windows) {
        let mut ps = std::process::Command::new("powershell");
        ps.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &format!("$ErrorActionPreference = 'Stop'; iex (irm -UseBasicParsing '{WINDOWS_INSTALLER_URL}')"),
        ]);
        return ps;
    }
    let mut sh = std::process::Command::new("sh");
    sh.args([
        "-c",
        "t=$(mktemp) && trap 'rm -f \"$t\"' EXIT && \
         if command -v curl >/dev/null; then curl -fsSL \"$0\" -o \"$t\"; else wget -qO \"$t\" \"$0\"; fi && \
         sh \"$t\"",
        INSTALLER_URL,
    ]);
    sh
}

/// The release the `dray-serve` beside this binary was built as, for a machine
/// whose app ships `dray`: its launches rewrite `dray` and never `dray-serve`,
/// so this binary's version would stop the installer at "already current" with
/// the server left behind. No `dray-serve` there is no pair to keep, so this
/// binary's tag; one too old to say is reinstalled.
fn serve_tag_beside(dir: &std::path::Path) -> Option<String> {
    let serve = dir.join(format!("dray-serve{}", std::env::consts::EXE_SUFFIX));
    if !serve.exists() {
        return Some(current_tag());
    }
    let out = std::process::Command::new(serve)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let version = String::from_utf8_lossy(&out.stdout);
    let version = version.trim().strip_prefix("dray-serve ")?;
    (out.status.success() && version != "dev").then(|| format!("cli-v{version}"))
}

/// The release tag this binary was built as — the one fact the installer cannot
/// work out for itself, since it cannot tell which `dray` on disk ran it.
fn current_tag() -> String {
    format!("cli-v{}", env!("CARGO_PKG_VERSION"))
}

/// Read off the version rather than stored, so there is no setting to drift
/// from the binary: a prerelease version is a beta build.
fn own_channel() -> &'static str {
    if env!("CARGO_PKG_VERSION").contains('-') { "beta" } else { "stable" }
}

/// Every agent reads the same SKILL.md format from its own home dir, so one
/// file lands in three places. Every install writes all of them: which agent
/// the user runs is not something the CLI can know, and a session with no
/// skill is told by its prompt to read one.
///
/// pi's is `.agents`, not `.pi` — its trust manager treats `~/.agents/skills`
/// as the user-global directory, where a project-local one needs trusting
/// first. Read out of the shipped binary rather than guessed: a skill written
/// to a directory pi does not read is a feature that fails in total silence.
const SKILL_HOMES: [&str; 3] = [".claude", ".codex", ".agents"];

fn install_skill() -> Result<(), String> {
    let home = std::env::home_dir().ok_or("could not resolve your home directory")?;

    for agent_home in SKILL_HOMES {
        let dir = home.join(agent_home).join("skills").join("dray");

        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;

        let path = dir.join("SKILL.md");
        std::fs::write(&path, SKILL)
            .map_err(|e| format!("could not write {}: {e}", path.display()))?;

        eprintln!("Installed the dray skill to {}", path.display());
    }

    Ok(())
}

/// Why the connect failed, in terms the caller can act on.
///
/// Three answers, because the caller does three different things with them.
///
/// `NotFound` and `ConnectionRefused` are the two shapes a closed app leaves —
/// no socket file, and a file with nobody behind it — and they are the only
/// kinds that say anything about whether it is running. Naming them explicitly
/// rather than using them as the fallback matters: `EAGAIN` from a full listen
/// backlog, a timeout, an interrupted call are all failures of *this connect*
/// with the app very much alive, and reporting them as a closed app sends the
/// reader to restart something that was never down.
///
/// `PermissionDenied` is the one that had a bug in it: it used to fall in with
/// the closed-app sentence, so an agent under Codex's default `workspace-write`
/// sandbox reported the user's app closed while it was open, and the only cure
/// there is went unnamed. It is deliberately *not* stated as a sandbox, because
/// this kind covers `EACCES` as well as `EPERM` — `connect(2)` returns it for
/// search permission on a path component and for write access to the socket
/// itself, neither of which any escalation fixes. So the sentence names both
/// causes and makes the cure conditional on the one escalation can help.
///
/// Everything else keeps the underlying error rather than being translated,
/// since a kind nobody anticipated is better read out than guessed at.
fn connect_failure(error: &std::io::Error, endpoint: &str) -> String {
    match error.kind() {
        ErrorKind::PermissionDenied => format!(
            "permission denied reaching Dray at {endpoint}. The app may well be \
             running: a sandbox, or the filesystem permissions on that path, \
             blocked the connection. If this command is sandboxed, retry this one \
             command with escalated permissions."
        ),
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            "Dray isn't running. Start the app and try again.".to_string()
        }
        _ => format!("could not connect to Dray at {endpoint}: {error}"),
    }
}

/// `" on <machine>"` for a session another machine runs, else nothing.
fn on_machine(session: &SessionSummary) -> String {
    session.machine.as_deref().map(|m| format!(" on {m}")).unwrap_or_default()
}

/// One request, one response, connection closed. With `--machine` the request
/// rides inside `on_machine`, and this machine's server carries it there.
fn send(request: Request) -> Result<Response, String> {
    Ok(send_once(request)?)
}

/// A request with no answer.
struct Lost {
    why: String,
    /// It went out whole, so it may have been carried out.
    sent: bool,
}

impl From<String> for Lost {
    fn from(why: String) -> Lost {
        Lost { why, sent: false }
    }
}

impl From<Lost> for String {
    fn from(lost: Lost) -> String {
        lost.why
    }
}

/// [`send`], telling a request that may have been carried out from one that
/// was not.
fn send_once(request: Request) -> Result<Response, Lost> {
    let endpoint = dray_proto::endpoint().ok_or_else(|| {
        report::noted("no_home");
        "could not work out where Dray is listening".to_string()
    })?;
    let request = match MACHINE.get() {
        Some(machine) => Request::OnMachine(OnMachine { machine: machine.clone(), request: Box::new(request) }),
        None => request,
    };
    send_to(&endpoint, request)
}

#[cfg(unix)]
fn connect(endpoint: &str) -> std::io::Result<std::os::unix::net::UnixStream> {
    std::os::unix::net::UnixStream::connect(endpoint)
}

/// The server's named pipe for this socket path (`dray_proto::pipe_name`).
/// Every instance busy reads as `ERROR_PIPE_BUSY`, which a moment cures.
#[cfg(windows)]
fn connect(endpoint: &str) -> std::io::Result<std::fs::File> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let pipe = dray_proto::pipe_name(endpoint);
    let mut tries = 0;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&pipe) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && tries < 50 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok(file) if !served_by_this_user(&file) => {
                return Err(std::io::Error::other(
                    "another account serves this pipe; nothing was sent",
                ))
            }
            other => return other,
        }
    }
}

/// Whether the pipe's server process runs as this process's user. The pipe
/// namespace is machine-wide and the name derivable, so another account can
/// take it before Dray starts; on Unix the socket's `0700` directory rules
/// that out. Anything unreadable answers no.
#[cfg(windows)]
fn served_by_this_user(pipe: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// The token user of `process`, in a buffer aligned for `TOKEN_USER`.
    unsafe fn user_of(process: HANDLE) -> Option<Vec<u64>> {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let read = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
        CloseHandle(token);
        (read != 0).then_some(buf)
    }

    // SAFETY: every handle is checked and closed; each SID is read from a
    // buffer the call that filled it sized.
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return false;
        }
        let server = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if server.is_null() {
            return false;
        }
        let theirs = user_of(server);
        CloseHandle(server);
        let (Some(theirs), Some(ours)) = (theirs, user_of(GetCurrentProcess())) else {
            return false;
        };
        let sid = |buf: &Vec<u64>| (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        EqualSid(sid(&theirs), sid(&ours)) != 0
    }
}

/// [`send`] to a socket the caller names.
fn send_to(endpoint: &str, request: Request) -> Result<Response, Lost> {
    let answer = exchange(endpoint, request);
    match &answer {
        Ok(Response::Error { .. }) => report::noted("refused"),
        Ok(_) => report::cleared(),
        // Each failure below noted its own reason.
        Err(_) => {}
    }
    answer
}

/// One request and its answer over a fresh connection.
fn exchange(endpoint: &str, request: Request) -> Result<Response, Lost> {
    let mut stream = connect(endpoint).map_err(|e| {
        report::noted(match e.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => "unreachable",
            ErrorKind::PermissionDenied => "permission_denied",
            _ => "connect_failed",
        });
        connect_failure(&e, endpoint)
    })?;
    let lost = |what: &str, e: std::io::Error| {
        report::noted("connection_lost");
        format!("could not {what}: {e}")
    };

    let line = encode_line(&Envelope::new(request)).map_err(|e| e.to_string())?;
    stream
        .write_all(line.as_bytes())
        .map_err(|e| lost("send the request", e))?;
    // Without this the app blocks reading a line that never terminates, because
    // this end is still notionally able to write more of it.
    stream
        .flush()
        .map_err(|e| lost("send the request", e))?;

    let mut response = String::new();
    BufReader::new(&stream)
        .read_line(&mut response)
        .map_err(|e| Lost { why: lost("read the response", e), sent: true })?;

    if response.trim().is_empty() {
        report::noted("connection_lost");
        return Err(Lost { why: "Dray closed the connection without answering.".into(), sent: true });
    }

    serde_json::from_str(&response).map_err(|e| {
        report::noted("protocol");
        // Cut off, it is no answer; whole, it is one this build can't read.
        Lost { sent: e.is_eof(), why: format!("could not parse the response: {e}") }
    })
}

/// Splits `issue link`'s positionals into the session and the issues it names.
///
/// The session is optional so that the documented invocation can name no
/// environment variable at all. The Claude Code harness refuses any command that
/// names one inside a worktree-isolated session — which is every session `dray
/// new` makes — so the documented `dray issue link "$DRAY_SESSION_ID" DRA-53`
/// was refused before it spawned, and refused silently: the agent read the
/// refusal, carried on, and the issue was never linked.
///
/// Shape tells the two apart, and they cannot collide: a session id is a uuid,
/// so five hyphen-separated groups, where an identifier is a team key and a
/// number, so two. That keeps the old `<session> <ISSUE>...` form parsing, which
/// it must — it is shipped, and an agent holding an older skill still emits it.
fn split_session_and_issues(
    mut given: Vec<String>,
    from_environment: Option<String>,
) -> Result<(String, Vec<String>), String> {
    let session_id = if given.first().is_some_and(|first| is_session_id(first)) {
        given.remove(0)
    } else {
        from_environment.ok_or(
            "no session named, and DRAY_SESSION_ID is not set: name the session, \
             as printed by `dray session ls`",
        )?
    };

    if given.is_empty() {
        return Err("name at least one issue, like DRA-53".into());
    }

    Ok((session_id, given))
}

/// Whether a positional is a session id rather than an issue identifier.
///
/// A uuid: 36 characters in groups of 8-4-4-4-12 hex. An identifier is a
/// letter-leading team key and a number, so it has two groups and can never
/// match this. The app reads Linear's own ids the same way, in `is_stable_id`.
fn is_session_id(value: &str) -> bool {
    value.len() == 36
        && value.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Which session is making this call, if one is. Injected into every agent Dray
/// spawns; absent when a person runs this in their own terminal, which is
/// ordinary rather than an error.
fn parent_session_id() -> Option<String> {
    std::env::var("DRAY_SESSION_ID")
        .ok()
        .filter(|v| !v.is_empty())
}

/// `--project` if given, else the repo the current directory sits in.
///
/// `None` is a real answer, not a failure: the app falls back to the calling
/// session's own project, and only refuses when there is no parent either.
fn resolve_project(explicit: Option<PathBuf>) -> Option<String> {
    if let Some(path) = explicit {
        // Made absolute here, as `add_video` resolves its file: a relative
        // path means this shell's directory, and the server stands in another
        // — under launchd that is `/`, so `--project .` matched no session.
        // Left as typed for another machine, where the path is that machine's.
        // A quoted `~` reaches here unexpanded, which is how a path names the
        // home of another machine; the server there expands it.
        let path = match MACHINE.get() {
            None => {
                let path = expand_home(path);
                std::path::absolute(&path).unwrap_or(path)
            }
            Some(_) => path,
        };
        return Some(path.to_string_lossy().into_owned());
    }

    repo_root(Path::new("."))
}

/// A leading `~` as this user's home, for a path the shell left unexpanded.
fn expand_home(path: PathBuf) -> PathBuf {
    let Ok(rest) = path.strip_prefix("~") else { return path };
    match std::env::home_dir() {
        Some(home) if rest.as_os_str().is_empty() => home,
        Some(home) => home.join(rest),
        None => path,
    }
}

/// The repo `dir` belongs to — its **main** worktree, not whichever linked one
/// we happen to be standing in.
///
/// `rev-parse --show-toplevel` answers the linked worktree, and that is what an
/// agent running in a Dray worktree session was putting on the wire as the new
/// session's project. The app then computed a `cwd` of
/// `<that worktree>/.claude/worktrees/<name>`, which `claude -w` never creates —
/// it resolves the repo for itself — so Changes, commit and PR all read a
/// directory that does not exist.
///
/// `worktree list` puts the main worktree first whatever you run it from, and
/// that is what `project_path` has always meant: the grouping key worktree
/// sessions list under.
fn repo_root(dir: &Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let root = main_worktree(&String::from_utf8(output.stdout).ok()?)?;
    // Git answers `C:/x/repo` on Windows; the spelling a reader types back.
    #[cfg(windows)]
    let root = root.replace('/', "\\");
    Some(root)
}

/// The first record's path, or `None` for a bare repo — nothing is checked out
/// there, so it is no place to run a session, and `None` sends the app to the
/// calling session's own project instead.
///
/// Not `-z`: that needs git 2.36, and anything older fails the command outright
/// and answers nothing. The line format is only ambiguous for a repo root with
/// a newline in its path.
fn main_worktree(porcelain: &str) -> Option<String> {
    let mut lines = porcelain.lines();
    let path = lines.next()?.strip_prefix("worktree ")?;

    // Records are separated by a blank line, so this reads the first one alone.
    if lines.take_while(|l| !l.is_empty()).any(|l| l == "bare") {
        return None;
    }

    (!path.is_empty()).then(|| path.to_string())
}

/// The CLI as completion scripts see it. clap_complete still lists hidden
/// commands, so theirs go in with no description, as bare names.
fn completion_command() -> clap::Command {
    let mut cmd = Cli::command();
    let hidden: Vec<String> =
        cmd.get_subcommands().filter(|c| c.is_hide_set()).map(|c| c.get_name().to_string()).collect();
    for name in hidden {
        cmd = cmd.mut_subcommand(name, |c| c.about(None).long_about(None));
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// A wrong answer either stops the installer with the server left behind
    /// or lets leaving beta downgrade it.
    #[test]
    #[cfg(unix)]
    fn hands_the_installer_the_servers_version() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("dray-serve-tag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(serve_tag_beside(&dir), Some(current_tag()), "no server: no pair");

        let serve = dir.join("dray-serve");
        let answer = |script: &str| {
            std::fs::write(&serve, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&serve, std::fs::Permissions::from_mode(0o755)).unwrap();
            serve_tag_beside(&dir)
        };
        assert_eq!(answer("echo 'dray-serve 0.14.0-beta.1'").as_deref(), Some("cli-v0.14.0-beta.1"));
        assert_eq!(answer("echo 'dray-serve dev'"), None, "a local build says nothing");
        assert_eq!(answer("echo usage >&2; exit 2"), None, "too old to answer");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Collapses every run of whitespace to one space, so an assertion about
    /// prose cannot fail over a line break.
    fn unwrapped(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn failure(kind: ErrorKind) -> String {
        unwrapped(&connect_failure(
            &std::io::Error::from(kind),
            "/Users/me/.dray/dray.sock",
        ))
    }

    const CURE: &str = "retry this one command with escalated permissions";
    const CLOSED: &str = "Dray isn't running. Start the app and try again.";

    /// The bug this arm exists for: a sandbox refusing the connect used to
    /// report the user's app closed, which is a false fact about their machine
    /// and names no cure.
    ///
    /// It must not overcorrect either. This kind is `EACCES` as well as
    /// `EPERM`, so the sentence has to leave room for plain filesystem
    /// permissions and make the escalation conditional — asserted here, because
    /// "that is a sandbox" is exactly what it said before and it was too sure.
    #[test]
    fn permission_denied_hedges_the_cause_and_names_the_conditional_cure() {
        let message = failure(ErrorKind::PermissionDenied);

        assert!(message.contains("/Users/me/.dray/dray.sock"));
        assert!(message.contains("The app may well be running"));
        assert!(message.contains("a sandbox, or the filesystem permissions"));
        assert!(message.contains(CURE));
        // The closed-app claim must not survive here, or the caller reads both
        // answers and reports the wrong one.
        assert!(!message.contains("isn't running"));
    }

    /// Both shapes a closed app actually leaves, and the only two: no socket
    /// file at all, and a file with nobody behind it. Measured on macOS —
    /// `ENOENT` and `ECONNREFUSED` respectively.
    #[test]
    fn only_the_two_closed_app_shapes_say_the_app_is_closed() {
        for kind in [ErrorKind::NotFound, ErrorKind::ConnectionRefused] {
            assert_eq!(failure(kind), CLOSED);
        }
    }

    /// These are failures of *this connect* with the app alive — a full listen
    /// backlog answers `EAGAIN`, a call can be interrupted or time out. Each
    /// used to be reported as a closed app, which sends the reader to restart
    /// something that was never down.
    #[test]
    fn a_failure_unrelated_to_liveness_claims_nothing_about_liveness() {
        for kind in [
            ErrorKind::TimedOut,
            ErrorKind::WouldBlock,
            ErrorKind::Interrupted,
        ] {
            let message = failure(kind);

            assert!(message.contains("could not connect to Dray at"));
            assert!(message.contains("/Users/me/.dray/dray.sock"));
            assert!(!message.contains("isn't running"));
            assert!(!message.contains(CURE));
        }
    }

    const SESSION: &str = "0198f0a2-1c5e-7000-8000-000000000000";

    /// One parser serves the bare form and `find`'s, so a target read off the
    /// line and a locator `find` built have to land on the same action.
    #[test]
    fn a_verb_reads_the_same_bare_or_after_find() {
        let action = |line: &[&str]| {
            let cli = Cli::parse_from([&["dray", "browser"][..], line].concat());
            let Command::Browser(args) = cli.command else { panic!("wrong subcommand") };
            browser_action(&args)
        };

        assert!(matches!(
            action(&["click", "@e1"]),
            Ok(BrowserAction::Click { at: Locator::Target { .. } })
        ));
        assert!(matches!(
            action(&["find", "text", "Submit", "click", "--exact"]),
            Ok(BrowserAction::Click { at: Locator::Text { exact: true, .. } })
        ));
        assert!(matches!(
            action(&["find", "role", "button", "type", "hi", "--name", "Search"]),
            Ok(BrowserAction::Type { at: Locator::Role { name: Some(_), .. }, text }) if text == "hi"
        ));
        assert!(matches!(
            action(&["get", "attr", "@e1", "href"]),
            Ok(BrowserAction::Get { what: Get::Attr { .. }, at: Some(_) })
        ));
        assert!(matches!(
            action(&["scroll", "down", "-100"]),
            Ok(BrowserAction::Scroll { amount, .. }) if amount == -100.0
        ));
        assert!(matches!(action(&["zoom", "150%"]), Ok(BrowserAction::Zoom { percent: 150 })));
        assert!(matches!(action(&["zoom", "reset"]), Ok(BrowserAction::Zoom { percent: 100 })));
        assert!(action(&["zoom", "big"]).is_err());
        assert!(action(&["zoom", "150%%"]).is_err());
        assert!(action(&["find", "text", "Submit"]).is_err());
        assert!(action(&["frob"]).is_err());
        // What clap used to refuse: a word nothing reads, a flag of another verb.
        assert!(action(&["click", "@e1", "garbage"]).is_err());
        assert!(action(&["back", "garbage"]).is_err());
        assert!(action(&["click", "@e1", "--full"]).is_err());
        assert!(action(&["find", "text", "Submit", "click", "-i"]).is_err());
        assert!(action(&["snapshot", "-i", "-s", "main"]).is_ok());
    }

    #[test]
    fn the_command_tree_is_well_formed() {
        Cli::command().debug_assert();
    }

    /// The title belongs to one issue. Applying it to all of them, or silently
    /// to the first, is a wrong link that reads exactly like a right one.
    #[test]
    fn metadata_describes_one_issue() {
        let args = Cli::try_parse_from([
            "dray", "issue", "link", SESSION, "DRA-53", "DRA-54", "--title", "One",
        ])
        .unwrap();

        let Command::Issue(IssueCommand::Link(args)) = args.command else {
            panic!("expected an issue link");
        };

        assert!(link_issues(args, false).is_err());
    }

    /// The shipped form. An agent holding an older skill still emits it, so it
    /// has to keep naming its own session and ignoring the environment.
    #[test]
    fn a_named_session_still_wins() {
        let split = split_session_and_issues(
            vec![SESSION.into(), "DRA-53".into(), "DRA-54".into()],
            Some("some-other-session".into()),
        );

        assert_eq!(
            split,
            Ok((SESSION.into(), vec!["DRA-53".into(), "DRA-54".into()]))
        );
    }

    /// The whole point: the documented invocation names no environment variable,
    /// because the Claude Code harness refuses a command that does inside a
    /// worktree — which is every session `dray new` makes.
    #[test]
    fn issues_alone_take_the_session_from_the_environment() {
        let split =
            split_session_and_issues(vec!["DRA-53".into(), "DRA-54".into()], Some(SESSION.into()));

        assert_eq!(
            split,
            Ok((SESSION.into(), vec!["DRA-53".into(), "DRA-54".into()]))
        );
    }

    /// The ambiguous case, and it is only apparent: a session id has five
    /// hyphen-separated groups where an identifier has two, so a leading
    /// `DRA-53` can never be read as the session it is being linked to.
    #[test]
    fn an_identifier_is_never_read_as_a_session() {
        assert!(!is_session_id("DRA-53"));
        assert!(!is_session_id(""));
        assert!(!is_session_id("0198f0a2-1c5e-7000-8000-00000000000z"));
        assert!(is_session_id(SESSION));

        // A lone identifier is the whole issue list, never the session.
        let split = split_session_and_issues(vec!["DRA-53".into()], Some(SESSION.into()));
        assert_eq!(split, Ok((SESSION.into(), vec!["DRA-53".into()])));
    }

    /// Run from a person's own terminal there is no session in the environment,
    /// so the refusal names the cure rather than linking to whatever it can find.
    #[test]
    fn without_a_session_anywhere_it_says_so() {
        assert!(split_session_and_issues(vec!["DRA-53".into()], None).is_err());
    }

    /// A session with nothing after it names no work. Same sentence the app
    /// answers with, so the two cannot drift into two ways of saying it.
    #[test]
    fn a_session_alone_is_refused() {
        assert_eq!(
            split_session_and_issues(vec![SESSION.into()], Some(SESSION.into())),
            Err("name at least one issue, like DRA-53".into())
        );
    }

    /// Both forms have to reach the parser before the split can see them, and
    /// `unlink` shares the arguments so it gains the short form too.
    #[test]
    fn both_forms_parse() {
        assert!(Cli::try_parse_from(["dray", "issue", "link", "DRA-53"]).is_ok());
        assert!(Cli::try_parse_from(["dray", "issue", "unlink", "DRA-53"]).is_ok());
        assert!(Cli::try_parse_from(["dray", "issue", "link", SESSION, "DRA-53"]).is_ok());
        assert!(Cli::try_parse_from(["dray", "issue", "link"]).is_err());
    }

    #[test]
    fn opting_out_of_the_worktree_is_explicit_and_takes_no_base() {
        let Ok(Cli { command: Command::Session(SessionCommand::New(new)), .. }) =
            Cli::try_parse_from(["dray", "session", "new", "x", "--no-worktree", "--project", "/srv"])
        else {
            panic!("not a create");
        };
        assert!(new.no_worktree);
        let Ok(Cli { command: Command::Session(SessionCommand::New(new)), .. }) =
            Cli::try_parse_from(["dray", "session", "new", "x"])
        else {
            panic!("not a create");
        };
        assert!(!new.no_worktree);
        // `--base` starts a worktree on a ref, which this has none to start.
        assert!(Cli::try_parse_from(["dray", "new", "x", "--no-worktree", "--base", "main"]).is_err());
    }

    #[test]
    fn no_project_names_no_folder_of_its_own() {
        let Ok(Cli { command: Command::Session(SessionCommand::New(new)), .. }) =
            Cli::try_parse_from(["dray", "session", "new", "x", "--no-project"])
        else {
            panic!("not a create");
        };
        assert!(new.no_project);
        for clash in ["--project=/srv", "--base=main", "--no-worktree"] {
            assert!(Cli::try_parse_from(["dray", "new", "x", "--no-project", clash]).is_err(), "{clash}");
        }
    }

    #[test]
    fn a_leading_tilde_is_home() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(expand_home("~".into()), home);
        assert_eq!(expand_home("~/notes".into()), home.join("notes"));
        assert_eq!(expand_home("~bob/x".into()), PathBuf::from("~bob/x"));
        assert_eq!(expand_home("/srv/~".into()), PathBuf::from("/srv/~"));
    }

    #[cfg(windows)]
    #[test]
    fn a_backslash_tilde_is_home_too() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(expand_home(r"~\notes".into()), home.join("notes"));
    }

    /// The old spellings still parse — agents with an older skill, and remote
    /// servers the app runs `dray service start` and `dray tunnel` on — and a
    /// bare group prints its help rather than acting.
    #[test]
    fn new_tree_and_old_spellings_parse() {
        let parses = |argv: &[&str]| Cli::try_parse_from(argv).map(|_| ()).map_err(|e| e.kind());
        for argv in [
            &["dray", "session", "new", "x", "--base", "main", "--title", "T"][..],
            &["dray", "session", "settle", SESSION, "--delete-worktree"],
            &["dray", "session", "set-aside", SESSION],
            &["dray", "session", "need", SESSION, "Pick: keep or drop the rename button"],
            &["dray", "session", "need", SESSION],
            &["dray", "session", "rename", SESSION, "New name"],
            &["dray", "session", "model", SESSION, "fable"],
            &["dray", "session", "model", SESSION, "opus", "--effort", "high"],
            &["dray", "session", "model", SESSION, "--effort", "low"],
            &["dray", "session", "model", SESSION],
            &["dray", "share", "start", "5173"],
            &["dray", "share", "ls", "--all", "--json"],
            &["dray", "server", "install", "--tools", "git,gh"],
            &["dray", "server", "tunnel", "on"],
            &["dray", "issue", "link", "DRA-53", "--session", SESSION],
            &["dray", "completion", "zsh"],
            &["dray", "new", "x", "--from", "main"],
            &["dray", "ls"],
            &["dray", "send", SESSION, "hi"],
            &["dray", "share", "5173"],
            &["dray", "setup", "--install", "git"],
            &["dray", "serve", "--port", "7317"],
            &["dray", "service", "start"],
            &["dray", "tunnel"],
        ] {
            assert_eq!(parses(argv), Ok(()), "{argv:?}");
        }
        let help = Err(clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand);
        for group in ["session", "server", "machine", "share", "draft"] {
            assert_eq!(parses(&["dray", group]), help, "{group}");
        }
        let Ok(Cli { command: Command::Session(SessionCommand::New(new)), .. }) =
            Cli::try_parse_from(["dray", "session", "new", "x", "--from", "main"])
        else {
            panic!("not a create");
        };
        assert_eq!(new.base.as_deref(), Some("main"));
        // Global, so it reads after the verb as well as before it.
        for argv in [
            &["dray", "--machine", "vps", "session", "ls"][..],
            &["dray", "session", "send", "id", "hi", "--machine", "vps"],
        ] {
            let cli = Cli::try_parse_from(argv).unwrap();
            assert_eq!(cli.machine.as_deref(), Some("vps"), "{argv:?}");
        }
    }

    /// `upload` is for Dray's own contributors (#1501): it runs, but neither
    /// `--help` nor a completion's description offers it.
    #[test]
    fn upload_runs_but_is_not_offered() {
        assert!(matches!(
            Cli::try_parse_from(["dray", "upload", "shot.png"]),
            Ok(Cli { command: Command::Upload(_), .. })
        ));
        let help = Cli::command().render_help().to_string();
        assert!(!help.contains("upload"), "{help}");
        let mut zsh = Vec::new();
        clap_complete::generate(clap_complete::Shell::Zsh, &mut completion_command(), "dray", &mut zsh);
        assert!(!String::from_utf8(zsh).unwrap().contains("Upload screenshots"));
    }

    /// Every bot verb rides `--machine` to that machine's server, `--ask`
    /// included (#1463), bar a routine whose default bot is this one's (#1461).
    #[test]
    fn machine_takes_bot_commands() {
        let refusal = |argv: &[&str]| {
            let cli = Cli::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
            assert_eq!(cli.machine.as_deref(), Some("vps"), "{argv:?}");
            machine_refusal(&cli.command)
        };
        for argv in [
            &["dray", "--machine", "vps", "bot", "ls"][..],
            &["dray", "bot", "ls", "--json", "--machine", "vps"],
            &["dray", "--machine", "vps", "bot", "new", "Ops", "--colour", "teal"],
            &["dray", "--machine", "vps", "bot", "send", "Ops", "hi"],
            &["dray", "--machine", "vps", "bot", "send", "--ask", "Ops", "hi"],
            &["dray", "--machine", "vps", "bot", "rename", "Ops", "Release"],
            &["dray", "--machine", "vps", "bot", "rm", "Ops"],
            &["dray", "--machine", "vps", "bot", "routine", "add", "PR", "look", "--every", "2h", "--bot", "Ops"],
            &["dray", "--machine", "vps", "bot", "routine", "ls"],
            &["dray", "--machine", "vps", "bot", "routine", "pause", "PR"],
            &["dray", "--machine", "vps", "bot", "routine", "resume", "PR"],
            &["dray", "--machine", "vps", "bot", "routine", "run", "PR"],
            &["dray", "--machine", "vps", "bot", "routine", "rm", "PR"],
        ] {
            assert_eq!(refusal(argv), None, "{argv:?}");
        }
        for argv in [
            &["dray", "--machine", "vps", "ask", "ls"][..],
            &["dray", "--machine", "vps", "transcription", "ls"],
        ] {
            assert_eq!(refusal(argv), None, "{argv:?}");
        }
        let add = refusal(&["dray", "--machine", "vps", "bot", "routine", "add", "PR", "look", "--every", "2h"]).unwrap();
        assert!(add.contains("--bot"), "{add}");
        assert!(refusal(&["dray", "--machine", "vps", "skill", "install"]).unwrap().contains("ask, transcription"));
    }

    #[test]
    fn the_worktree_cannot_be_named_either() {
        // An agent has no basis for picking a name, Dray generates a readable
        // one, and a caller-supplied name is one more thing that can collide.
        assert!(Cli::try_parse_from(["dray", "new", "x", "--worktree-name", "n"]).is_err());
    }

    #[test]
    fn the_skill_carries_frontmatter_claude_code_can_read() {
        assert!(SKILL.starts_with("---\n"), "skill needs YAML frontmatter");
        assert!(SKILL.contains("\nname: dray\n"));
        assert!(SKILL.contains("\ndescription: "));
    }

    #[test]
    fn a_bare_repo_is_no_project() {
        assert_eq!(main_worktree("worktree /srv/repo.git\nbare\n"), None);
    }

    #[test]
    fn only_the_first_record_is_read() {
        // `bare` on a later record would be a repo that has no main worktree
        // at all, but reading past the blank line is how a second record's
        // attribute gets mistaken for the first one's.
        let porcelain = "worktree /a\nHEAD abc\nbranch refs/heads/main\n\nworktree /b\nbare\n";
        assert_eq!(main_worktree(porcelain).as_deref(), Some("/a"));
    }

    #[test]
    fn nothing_at_all_is_no_project() {
        assert_eq!(main_worktree(""), None);
        assert_eq!(main_worktree("HEAD abc\n"), None);
    }

    /// The one that matters, and it needs a real linked worktree: the whole
    /// defect was a git subcommand answering differently depending on which
    /// directory it ran in, which no string fixture can show.
    #[test]
    fn resolving_from_inside_a_worktree_answers_the_repo() {
        let Some(repo) = scratch_repo() else {
            return;
        };

        let tree = repo.join(".claude").join("worktrees").join("child");
        git(&repo, &["worktree", "add", "-q", tree.to_str().unwrap()]);

        let root = repo.to_string_lossy().into_owned();
        assert_eq!(repo_root(&repo).as_deref(), Some(root.as_str()));
        assert_eq!(repo_root(&tree).as_deref(), Some(root.as_str()));

        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn a_plain_directory_is_no_project() {
        let dir = std::env::temp_dir().join(format!("dray-clitest-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        assert_eq!(repo_root(&dir), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A throwaway repo with one commit, canonicalized because git prints real
    /// paths and macOS hands out `/var/…` symlinks into `/private/var/…`.
    /// `None` when there is no usable git, which is not a failure worth failing
    /// the suite over.
    fn scratch_repo() -> Option<PathBuf> {
        let dir = std::env::temp_dir().join(format!("dray-clitest-{}", std::process::id()));
        // A run that failed before its cleanup would otherwise leave a repo
        // here whose `child` worktree already exists.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        let dir = std::fs::canonicalize(&dir).ok()?;
        // Windows' canonical form is `\\?\C:\…`, which git never prints.
        #[cfg(windows)]
        let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));

        if !git(&dir, &["init", "-q", "."]) {
            return None;
        }
        git(&dir, &["config", "user.email", "t@example.com"]);
        git(&dir, &["config", "user.name", "Test"]);
        std::fs::write(dir.join("keep.txt"), "a\n").ok()?;
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-qm", "init"]);

        Some(dir)
    }

    fn git(at: &Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
            .current_dir(at)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    }
}
