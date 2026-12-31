use std::collections::HashSet;
use std::sync::Arc;

use dray_core::events::AgentEvent;
use dray_core::harness::Harness;
use dray_core::issues::{Issue, IssueRef, IssueTracker};
use dray_core::models::{Effort, ModelId};
use dray_core::org_link::LinkedOrg;
use dray_core::projects::Project;
use dray_core::store::SessionIndexItem;
use rune::{App as Host, AppHandle, El, KeyEvent, Mods, PanicReport, Tx, WindowPointerEvent};
use serde_json::Value;
use ui_cloud::Unsent;
use ui_machines::kept::SeenPr;
use ui_store::{Errand, GiveBack, Prompt, Read, TermTab};
use ui_turns::{Event, Item, Run, Transcript};
use ui_wire::Reply;

use crate::{App, DigitRow, HostCall, Notice, NoticeKind, Report, Sound, Tab, TabAct, Turn};

/// What the main column shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    /// The new-task composer, and what the app opens on without the Feed.
    #[default]
    NewTask,
    /// The selected session.
    Task,
    Issues,
    Pulls,
    NewBot,
    Settings,
    /// What waits on the reader and what has finished, and what the app opens on
    /// where the reader has it on ([`App::feed_on`]).
    Feed,
}

impl Page {
    /// Whether it stands where a task would, so none is open behind it. A new
    /// bot's dialog lies over the new task's page.
    pub fn is_new(self) -> bool {
        matches!(self, Page::NewTask | Page::NewBot | Page::Feed)
    }
}

/// The tabs of a task, in the titlebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Chat,
    Browser,
    Changes,
    Files,
    Terminal,
    /// One subagent's or background task's transcript. Which one, [`App::runs`] says.
    Run,
    /// A bot row's Diff or Files tab, on a session picked at the head of its list.
    Pick,
}

/// The right panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelTab {
    #[default]
    Tasks,
    Changes,
    Pull,
    Issue,
    Docs,
    More,
    Plan,
}

/// What the panel has to know of a tab before it draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabFacts {
    /// Its live ones, where there are several: the titlebar then names none.
    pub count: Option<usize>,
    /// The panel opens on it where the reader has picked none: an open pull request.
    pub leads: bool,
    /// Whether it is reading now. `None` where it has nothing to re-read, which
    /// draws no Refresh.
    pub refreshing: Option<bool>,
}

/// A section of the More tab that another part draws. The todo list and the
/// attachments are the panel's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum More {
    /// Subagents and background tasks.
    Runs,
    Library,
    Routines,
    /// Drawn in place of every section while it is there: a routine's details,
    /// a library document.
    Detail,
}

/// Which player a changelog's recording is in.
pub const CHANGELOG_PLAYER: &str = "changelog";

/// A picture or a recording, by its path on the session's machine, an
/// `http(s)` address, or a `data:` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub src: String,
    pub name: String,
    pub video: bool,
}

/// The key of the prompt's box for `session`, `None` being the new task's: what
/// `Tx::focused` says while the reader is in it.
pub fn composer_field(session: Option<&str>) -> String {
    format!("composer-{}", session.unwrap_or("new"))
}

/// The key of the form a waiting question is answered in.
pub const QUESTION_FORM: &str = "question-form";

/// A spot on screen some part fills. Whoever draws the frame asks for it by
/// name, so a part can be written, or be missing, without its neighbours knowing.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    /// Exactly one part answers these: the first in the registry that does.
    Frame,
    Titlebar,
    Sidebar,
    /// The foot of the sidebar.
    SidebarFoot,
    /// The space's name in the titlebar, left of the gear. Nothing while no space exists.
    SpaceSwitcher,
    Page(Page),
    View(View, &'a str),
    /// The panel beside a session's chat, with its tabs. Its body is a [`Place::Panel`].
    RightPanel(&'a str),
    Panel(PanelTab, &'a str),
    /// The composer: a session's, or the new task's for `None`.
    Composer(Option<&'a str>),
    /// One transcript event that is not prose and not a tool call: a merge or
    /// issue card, a secret's row.
    Row(&'a str, &'a Arc<AgentEvent>),
    /// A tool call or a group of them, in the transcript that holds its results.
    Work(&'a str, &'a Transcript, &'a Item),
    /// An open card: a permission, a question, a secret or the vault. Secrets
    /// asked for together come as the first; `turns::secret_card` has the rest.
    Ask(&'a AgentEvent),
    /// A subtask's open card, over its parent's composer.
    AskBeside(&'a AgentEvent),
    /// The branch and directory at the titlebar row's far end, for a session.
    Branch(&'a str),
    /// One of Settings' tabs, by its id.
    SettingsTab(&'a str),
    /// Over a page that starts in the upper middle, and it alone, out to its card's edge: where a drag would drop.
    Over(Page),
    /// What a bot's empty chat opens on. The new task then draws as a chat already
    /// under way, this in the transcript's place and the composer below it.
    Welcome,
    /// The web page itself: a session's browser and the tab's id. The engine draws it.
    WebPage(&'a str, i64),
    /// A split pane that is one browser tab: its session's browser, and the tab.
    WebPane(&'a str, i64),
    /// One server's agents and their sign-ins, by its id: the last step of
    /// installing Dray there.
    ServerAgents(&'a str),
    /// A Tailscale control inside a server's row.
    Tailscale(Tailscale<'a>),
    /// The panel beside the issues and pull requests pages: its frame.
    PagePanel(Page),
    /// What the panel beside a page holds: the picked row's details, or `None` with none picked.
    Detail(Page),
    /// One issue's own text, people and comments, for the issues page's panel.
    Issue(&'a IssueRef),
    /// The Default size row of a connected sandbox account's card, by account
    /// id. `None` where its plan has no sizes.
    SandboxSize(&'a str),
    /// A connected sandbox account's project bases, under its sign-ins.
    SandboxBases(&'a str),
    /// The marketplace's section, at the foot of Settings' Sandboxes tab.
    PluginMarket,
    /// The titlebar's right end, before the window's buttons: what opens and shuts the panel.
    PanelToggle,
    /// The files pinned to a composer, over its text. Takes no room while there
    /// are none, but the composer draws it always: that is how it says where it sends.
    Attachments(Tray<'a>),
    /// "Drop to attach", over the composer's card. The card draws it last.
    DropToAttach,
    /// Settings, over the whole window. The frame stays mounted, hidden, behind it.
    Settings,
    /// Above Settings' list of tabs: who is signed in.
    SettingsAccount,
    /// The Issues page before any tracker is on it.
    FirstTracker,
    /// The Issues page's name, which is its tracker, and the menu of the others.
    TrackerSwitch,
    More(More, &'a str),
    /// One run's row, for a list of another part's: a bot's Tasks tab. With when
    /// it ended, which a finished one shows.
    RunRow(&'a str, &'a Run, Option<&'a str>),
    /// A tool call drawn on its own and already open, never as a link to its run.
    OpenCall(&'a str, &'a Transcript, &'a Event),
    /// The call being written now: the tool's name, and its arguments so far.
    LiveCall(&'a str, &'a str),
    /// A recording played where a message names it: which player, the pictures
    /// and recordings of that message in page order, and this one's place there.
    /// [`CHANGELOG_PLAYER`]'s fills its column, as a `<video>` of its own does.
    Player(&'a str, &'a [Shown], usize),
    /// A picture's or a recording's thumbnail, cropped to fill its box.
    Thumb(&'a Shown),
    /// The full-window viewer over a set, at one of it. It asks for what comes
    /// next with [`Action::Viewer`], which whoever drew it takes.
    Viewer(&'a [Shown], usize),
    /// One terminal of a row on its own, where no session's browser sits beside
    /// it: a sign-in's, in a dialog. Its links leave for the system browser.
    Terminal(&'a str, &'a TermTab),
    /// The new-task composer's agent and model picker on its own, bound to the
    /// same pick: what New bot starts a chat on. With the machine the bot will
    /// run on, whose agents it offers, and those to mark as signed out there.
    ModelPicker(&'a str, &'a [Harness]),
    /// An open markdown file in the Files view, by its files key and path, as
    /// its draft stands: rendered or in the editor, under what is stale about
    /// it. `None` where it has no draft, and Files draws the text it read.
    FileDoc(&'a str, &'a str),
    /// What sits at the head of a list whose session the reader picks: a bot
    /// row's Files or Diff tab, by its key. `None` for any other.
    PickHead(&'a str),
    /// One pull request drawn whole, for the pull requests page's pane.
    PullBody(&'a PullBody<'a>),
    /// A model picker over a pick that is no session's, on the server its task
    /// would run on. It answers with [`Action::PickStartModel`].
    StartModel(&'a ModelPick, &'a str),
    /// A machine picker over a repo's `checkouts`, for a task that is not the
    /// new-task page's, and the one it would run in. Nothing where there is no
    /// choice to name. It answers with [`Action::PickStartMachine`].
    StartMachine(&'a [Project], &'a str),
    /// A bot's subagents and background tasks, under its task list.
    BotRuns(&'a str),
    /// The agent, model, effort and speed a composer sends on, right after its `+`.
    ComposerModel(Option<&'a str>),
    /// The stance it sends on, last of its pickers. Never drawn in a bot's chat.
    ComposerStance(Option<&'a str>),
    /// A bot's tasks at a glance, at the right end of its composer's toolbar.
    TaskStatus(&'a str),
    /// What the next message replies to, inside the composer's card and over
    /// everything it will carry. `None` while nothing is.
    Replying(&'a str),
    /// The row tucked behind the top edge of a session's composer card, drawn
    /// straight over it with nothing between.
    Handoff(&'a str),
    /// At the right end of the line under the new task's box: its agent has an update.
    AgentUpdate,
    /// What a tab dragged out into a card of its own shows, by its row's session
    /// and its key there: one open file (`file:<path>`), or a bot's pick
    /// (`pick:<id>`) whether or not it is the one lit.
    TabBody(&'a str, &'a str),
    /// "Waiting on you", at the foot of a session's transcript: after a bot
    /// chat's waiting prompts, and before the open cards of either.
    Waiting(&'a str),
    /// An open card as a post in the Feed has it, under its name line: what is
    /// asked, and a question's rows. [`Place::PostAnswers`] has a permission's buttons.
    PostAsk(&'a AgentEvent),
    /// The buttons that answer a permission's post, which the Feed draws its
    /// own Reply after. `None` for a card that has none.
    PostAnswers(&'a AgentEvent),
    /// Two made-up posts as the Feed draws them, a picture for its card in Labs.
    FeedSample,

    /// Every part that answers these is drawn, in registry order.
    AboveComposer(Option<&'a str>),
    /// One of the split cards and gaps beside a task's own card, left of it for
    /// `true`, counted from the left. Asked for until there is none.
    SplitCards(&'a str, bool, usize),
    ComposerTools(Option<&'a str>),
    /// Left of Send, on Send's side of the composer: the microphone.
    ComposerSend(Option<&'a str>),
    /// Laid over the composer's card, under what is in it, on a new task's too.
    ComposerGlow(Option<&'a str>),
    /// The buttons at the foot of the icon rail, over the space and the gear.
    RailFoot,
    /// The menu open over a composer, `None` while none is. It places itself
    /// against its parent, which is the card's own size, and is drawn after it.
    ComposerMenu(Option<&'a str>),
    /// Over the whole window: notices, dialogs, a picker.
    Overlay,
    /// Over everything, a break's screen included: the question a quit asks.
    Top,
    /// The full-window page of a part whose [`Part::cover`] says it is up.
    Cover,
    /// The mute button in the titlebar row of a full-window page. Exactly one part answers it.
    MuteButton,
    /// Behind a page's contents, on its card, clipped with it and taking no
    /// click. Every part's is drawn, the first of them lowest. The card is wrapped in
    /// [`crate::over_backdrop`] while there is one.
    Backdrop(Page),
    /// The foot of a page, in the room its contents leave above it.
    Foot(Page),
    /// Over the new task's wordmark, in its 120 × 40 box.
    OnWordmark,
}

/// What a full-window page leaves of the app under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cover {
    /// The app stays drawn under it, menus and dialogs too, and the shortcuts of
    /// the app as a whole still answer: theme, zoom, Settings. The break screen's.
    Veil,
    /// The app stays as it was, out of reach of keys and the pointer.
    Over,
    /// The app is not drawn at all.
    Instead,
}

/// What `add-server` draws for the Servers tab. See [`Place::Tailscale`].
#[derive(Clone, Copy)]
pub enum Tailscale<'a> {
    /// What it still wants on a server: the server's id, and `need` as `RemoteAccess` carries it.
    Need(&'a str, &'a Value),
    /// The Tailscale half of turning Remote on for a server. A press is a [`ServerAsk::PickTailscale`].
    Choice(&'a str),
    /// The page's own way to the setup guide.
    Note,
}

/// What the Servers tab and the dialogs that add a server ask of each other.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerAsk {
    /// Open Add server, over the orgs a new one can go in.
    Add(Vec<LinkedOrg>),
    /// The orgs moved, for an Add server that may be open.
    Orgs(Vec<LinkedOrg>),
    /// The Servers tab has gone from the screen, and its dialogs go with it.
    Leave,
    /// Ask whether a saved server's host key is right, then connect it. `fix` as `ServerInfo` carries it.
    Trust { id: String, line: String, fix: Value },
    /// Put Dray on a saved server that has none.
    SetUp { id: String, line: String, name: String },
    /// Remote is to come on over Tailscale, on the server with this id.
    PickTailscale(String),
    /// Link a server just added to `org`, once it answers.
    Link { server: String, org: LinkedOrg },
}

/// What the attachments need to know of the composer they are drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Tray<'a> {
    /// Its session, or an open draft's key. `None` is a fresh new task.
    pub key: Option<&'a str>,
    pub new_task: bool,
    /// The machine it sends to.
    pub server: &'a str,
    /// Whether the picked model can be handed an image at all.
    pub takes_images: bool,
}

/// What a composer holds, for the menus over it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typing {
    /// The task it writes to, or the new one's for `None`.
    pub session: Option<String>,
    pub text: String,
    /// In bytes, as Rune's editor counts.
    pub caret: usize,
    /// Where its agent runs. `None` with no project picked.
    pub cwd: Option<String>,
    pub harness: Option<Harness>,
}

/// Something one part asks of the rest. It is offered to each in registry
/// order until one takes it; what no part takes, [`App`] does itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Select a session and show its chat.
    Open(String),
    Go(Page),
    Show(View),
    /// `None` shuts the right panel.
    Panel(Option<PanelTab>),
    OpenFile {
        session: String,
        path: String,
        line: Option<u32>,
    },
    /// A web link, which opens in the task's own browser.
    OpenUrl(String),
    /// Put text at the composer's caret.
    Insert(String),
    /// A composer's text or caret moved, or it came on screen.
    Typed(Typing),
    /// A menu's pick: put this whole text in `session`'s composer, and the caret there.
    Compose {
        session: Option<String>,
        text: String,
        caret: usize,
    },
    /// A composer sent this text.
    Sent {
        session: Option<String>,
        text: String,
    },
    /// A tab's id, and after a slash what to open it on: `spaces/new`.
    OpenSettings(&'static str),
    /// Something the reader asked for failed, in a sentence said over the
    /// composer. A card of its own is [`Action::Raise`].
    Notice(String),
    /// A split pane's own cross, by its session and the key of the tab it shows.
    ClosePane(String, String),
    Server(ServerAsk),
    /// Put a card on the notice stack.
    Raise(Notice),
    /// Take a card off it: what it was about, and its kind, or every kind.
    Retire(String, Option<NoticeKind>),
    Play(Sound),
    /// A desktop banner that opens `session` when clicked.
    Banner {
        session: String,
        kind: NoticeKind,
        title: String,
        body: String,
    },
    /// Settle a task as the reader does: the write, then its sound and the
    /// offer to delete its worktree.
    Settle(String),
    /// Show the sidebar's drafts.
    OpenDrafts,
    /// Ask for a key to this sandbox provider, a built-in's id or a plugin's.
    ConnectSandbox(String),
    /// A sandbox account's sign-ins, key or upkeep moved: whoever shows it
    /// reads it again. Offered to every part, so none may take it.
    SandboxChanged(String),
    /// Looks for a newer Dray. One the reader asked for says what it found.
    CheckUpdates {
        by_hand: bool,
    },
    /// Restarts into the update already downloaded.
    InstallUpdate,
    /// Open the attach-project dialog on the server the picker shows. `None` is
    /// this machine.
    AttachProject(Option<String>),
    /// Point the new task at the project at this path, as an attach ends, or at
    /// none where nothing is left.
    PickProject(Option<String>),
    /// Uncommitted files are in the way of `branch`: ask what becomes of them, in
    /// a popover over the element keyed `over`. Open, it is `App::menu` "branch-switch".
    AskSwitch {
        branch: String,
        dirty: u32,
        over: String,
    },
    /// Check `branch` out, shelving the uncommitted files or bringing them along.
    SwitchBranch {
        branch: String,
        stash: bool,
    },
    /// Delete a task's worktree and keep the task. `ask` says first what it
    /// costs. `quiet` is the app's own pass on settling, whose refusal nobody hears.
    DeleteWorktree {
        session: String,
        ask: bool,
        quiet: bool,
    },
    /// Raise the dialog that signs in to a tracker, by its id.
    ConnectTracker(String),
    /// `ui-issues` holds a new answer of which trackers there are and who is
    /// signed in to them.
    TrackersRead,
    /// A run pressed in the chat, by its spawning call: its tab, or for a shell
    /// its row in the panel.
    OpenRun {
        session: String,
        run: String,
    },
    /// Look at a message's pictures and recordings over the whole window, from
    /// the one at `at`. Sent again while they are up, it changes the set and
    /// stays on the one shown.
    ViewMedia {
        items: Vec<Shown>,
        at: usize,
    },
    /// The open viewer moves to that [`Shown::src`], or `None` to shut.
    Viewer(Option<String>),
    /// Look at a composer's pictures full size, starting on the one at `at`.
    /// Closing them gives the composer its caret back.
    OpenPictures {
        pictures: Vec<Picture>,
        at: usize,
    },
    /// Put the caret back in the composer on screen.
    FocusComposer,
    /// Add text to the end of a composer's draft, a space between, whether or
    /// not it is on screen. `None` is the new task's.
    AppendDraft {
        composer: Option<String>,
        text: String,
    },
    /// Put `new` where `old` last stands in the draft, or at its end if it is gone.
    ReplaceInDraft {
        composer: Option<String>,
        old: String,
        new: String,
    },
    /// The composer's own error line. `None` clears it.
    ComposerError(Option<String>),
    /// A task from a bot's chat or its Tasks tab, which opens as a tab in the
    /// bot's row. `alone` (⌘-click) goes to it with a row of its own.
    OpenTask {
        id: String,
        alone: bool,
    },
    /// Open a bot's chat, or the empty one a bot starts on.
    OpenBot(String),
    /// A routine of the bot whose chat is on screen, by its id: its details, in
    /// the panel's More tab.
    OpenRoutine(String),
    EditBot(String),
    /// Ask whether to delete a bot.
    DeleteBot(String),
    /// About to show this project's task: the project filter goes to it, or to
    /// All where it has no entry. Said before the task opens.
    Follow(String),
    /// The space up is gone: the window goes back to every project.
    LeaveSpace,
    /// The click a step through the projects makes.
    Tick,
    /// An issue named in a prompt or a card, which the issues page shows.
    OpenIssue(IssueRef),
    /// A status or priority the tracker refused. A notice, unless a part draws it better.
    IssueFailed {
        identifier: String,
        why: String,
    },
    /// The new browser tab on screen becomes one of [`App::turns`](crate::App::turns).
    Turn(Turn),
    /// A merge the reader pressed went through.
    Merged,
    /// A write to the pull request in the panel went through, a merge included.
    PullWritten,
    Terminal(TermAct),
    /// Puts up the New issue form, on this tracker and place. `None` takes it
    /// down as leaving the page does, keeping what was typed.
    NewIssue(Option<(IssueTracker, Option<String>)>),
    /// The form filed one.
    IssueFiled(Box<Issue>),
    /// Show an issue in a chat's Issue tab without linking it: an issue card's press.
    ShowIssue {
        session: String,
        issue: IssueRef,
    },
    /// Bring the sign-in gate up over the app (`askSignIn`).
    SignIn,
    /// The reader chose Sign out, so the gate it leads to doesn't say they were signed out.
    SignedOut,
    /// A [`Cover`] came down, so what was under it is seen now.
    Uncovered,
    /// Put a failed send's words back in the composer they came from.
    GiveBack(GiveBack),
    /// A prompt its server took, so a draft of it can go.
    PromptSent(Prompt),
    /// Where something a [`Place::Backdrop`] keeps clear of now lies, in window
    /// points, or `None` once it is gone. Whoever draws it says so from `on_layout_tx`.
    Lies(Landmark, Option<[f32; 4]>),
    /// The cursor over a page with a backdrop, in window points; `None` as it leaves.
    PagePointer(Option<[f32; 2]>),
    /// The window came on screen, or went off it: hidden, minimised, or covered whole.
    WindowShown(bool),
    /// Something done to one of a session's open files, by its files key.
    File {
        files: String,
        path: String,
        ask: FileAsk,
    },
    /// A read of an open file landed; its state is in `store.files`.
    FileRead {
        files: String,
        path: String,
    },
    /// A tab of a session's row went, by its key there: what ⌘⇧T brings back.
    TabClosed {
        session: String,
        key: String,
    },
    /// The comments now ticked in a [`Place::PullBody`], by key.
    PickComments(Vec<String>),
    PickStartModel(ModelPick),
    /// The checkout picked in a [`Place::StartMachine`], by its path.
    PickStartMachine(String),
    /// The composer's agent is about to move to this one. Taken by a part that
    /// has something to settle first, and then moves it itself. `step` is the
    /// chord walking the agents, which passes one that is taken.
    PickAgent {
        harness: Harness,
        step: bool,
    },
    /// [`Action::PickAgent`], for a model of the agent already picked.
    PickModel {
        model: ModelId,
        effort: Option<Effort>,
        step: bool,
    },
    /// Read again what that tab of the panel shows, for the session on screen or
    /// the row a page has open.
    RefreshPanel(PanelTab),
    /// The reader asked to quit: the window's close button or ⌘Q. Whoever takes
    /// it asks them, then calls `confirm_quit` or `dismiss_quit`; where nobody
    /// does, the app quits.
    Quit,
    /// The Mac menu's Check for Updates….
    CheckForUpdates,
    /// Send what the composer holds, as Enter would.
    Submit,
    /// Open the session a notice or a banner names, or its parent where it is hidden.
    OpenNotice(String),
    /// Start a task in the project at this path, on the machine it last ran on.
    NewTaskIn(String),
    /// Put a saved draft back in the new-task composer, by its id.
    OpenDraft(String),
    DeleteDraft(String),
    /// Dictation into the new task started or ended.
    Dictating(bool),
    /// The composer's controls moved ([`ui_store::Controls`]).
    Picked,
    /// The new-task composer hands its text over to be sent, as the session of
    /// this id. Said before the composer clears and before that session opens.
    /// It ends in a [`Action::PromptSent`] or [`Action::GiveBack`] with this id.
    Sending(String),
    /// Something a send waits on. Whoever does it answers `Store::ran`.
    Errand(u64, Errand),
    /// The machine picked for a new task could not take its project, and why.
    NotPlaced(String),
    /// Send this to the session on screen as if it had been typed, leaving what
    /// is in its box alone: a handoff button.
    SendPrompt(String),
    /// Count something. It goes unanswered, and a failure is never said.
    Report(Report),
    /// A task picked in a bot's "Waiting on you": light the bot's reply to its
    /// last report in the chat on screen, or open the task where there is none.
    LightTask(String),
    /// The reader answered this open card, with what they said to it. It is said
    /// again as an error, and why, where the answer never landed. Offered to every part.
    Answered {
        request: String,
        said: Result<String, String>,
    },
    /// The Feed was turned on or off. Said before the page moves off it.
    FeedTurned(bool),
}

/// A call the server refused, or that never reached it.
pub struct FailedCall<'a> {
    pub cmd: &'a str,
    pub args: &'a Value,
    /// It went to another machine than this one.
    pub remote: bool,
    pub error: &'a Value,
}

/// Which pull request a [`Place::PullBody`] draws, and what is ticked in it.
#[derive(Clone, Copy, Debug)]
pub struct PullBody<'a> {
    /// A checkout's path, or `github:owner/name`: where its reads are asked.
    pub cwd: &'a str,
    pub branch: &'a str,
    pub number: u64,
    pub url: &'a str,
    /// The freshest its list has, so one that moved is described again.
    pub updated_at: &'a str,
    /// Keys of the ticked comments: a comment's id, or its url and time with a
    /// NUL between from a server older than ids.
    pub picked: &'a HashSet<String>,
    /// What "Select unresolved" ticks.
    pub unresolved: &'a [String],
}

/// What a task started away from the composer runs on.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPick {
    pub harness: Harness,
    pub model: ModelId,
    pub effort: Option<Effort>,
    pub fast: bool,
}

/// What a page's backdrop keeps clear of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    /// The new task's form: the wordmark, the toolbar and the box.
    Composer,
    /// The list open below the box: files, tasks or commands.
    ComposerList,
}

/// A picture as its viewer shows it.
#[derive(Clone, PartialEq)]
pub struct Picture {
    /// A `data:` URL, or a path on This Mac's server.
    pub src: Arc<str>,
    pub name: String,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        // Not its source, which can be megabytes of base64.
        write!(f, "Picture({})", self.name)
    }
}

/// What the titlebar asks of a row's terminals. Each names the row first; the
/// tabs themselves are read off `store.terminals`.
#[derive(Clone, Debug, PartialEq)]
pub enum TermAct {
    /// Puts the tab in the row, lights it and gives it the keyboard.
    Open(String, TermTab),
    /// Puts it in the row and leaves the reader where they are.
    Restore(String, TermTab),
    /// Lights the tab with this key.
    Light(String, String),
    /// Puts the row back on its own view.
    Unlight(String),
    /// Closes the tab with this key and ends its shell.
    Close(String, String),
    /// Gives the row's lit terminal the keyboard, as a menu that opened it shuts.
    Focus(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAsk {
    Activate,
    /// Back in the row, without switching to it.
    Reopen,
    /// A part above `files` that takes this holds the tab open: unsaved edits.
    Close,
}

/// The slow half of a command this machine answers itself. It runs on a thread
/// of its own.
pub type Work = Box<dyn FnOnce() -> Reply + Send>;

/// One screen or behaviour, in a crate of its own under `parts/`.
///
/// A part is a unit struct. What it remembers goes in a struct it keeps on the
/// app with [`App::part_mut`], so the view can read it and nobody else names it.
#[allow(unused_variables)]
pub trait Part: Sync {
    fn id(&self) -> &'static str;

    /// Whether the composer for `session` may not send while things stand as they do.
    fn blocks_send(&self, session: Option<&str>, app: &App) -> bool {
        false
    }

    /// Why sending waits though nothing is wrong, as Send's tooltip says it.
    fn holds_send(&self, session: Option<&str>, app: &App) -> Option<String> {
        None
    }

    /// The composer on screen is recording or transcribing, which hides Send.
    fn dictating(&self, app: &App) -> bool {
        false
    }

    /// Once, at launch, before the first frame.
    fn init(&self, app: &mut App) {}

    /// Sets the real window up before it opens: menus, what the OS tells it. A
    /// snapshot never calls this. Rune keeps one of each hook, so say here only
    /// what no other part does; `focus` is the app's own and reaches them all.
    fn window(&self, host: Host<App>, app: &mut App) -> Host<App> {
        host
    }

    /// Answers a command that never reaches the server, as Tauri's own do in
    /// the React app. `None` where it is not this part's.
    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        None
    }

    /// Draws `place`, or `None` where it is not this part's. Runs on every
    /// redraw: no I/O, and anything long goes behind `rune::memo`.
    fn draw(&self, place: Place, app: &App) -> Option<El> {
        None
    }

    /// The window is up. Never runs in a snapshot, or a launch that failed to open one.
    fn opened(&self, app: &mut App) {}

    /// Adds what the whole window hears, such as files dropped anywhere on it.
    fn hears(&self, window: El, app: &App) -> El {
        window
    }

    /// What the right panel needs to know of `tab` for `session`, or `None` where
    /// this part has nothing in it. An empty `session` asks of a page's panel.
    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        None
    }

    /// The tabs of `view` it keeps in a titlebar row, in the order they opened.
    /// `None` while they load, or where `view` is not its own. Runs on every
    /// redraw. The browser's row is the session its pages are on, which for a
    /// bot is its oldest chat; Files' is a files key.
    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<Tab>> {
        None
    }

    /// Acts on a tab of its own; `None` where the key is not. See [`TabAct`].
    fn tab(&self, row: &str, act: TabAct, app: &mut App, tx: &mut Tx) -> Option<Value> {
        None
    }

    /// The `tabs` part's answer to [`App::turns`].
    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        None
    }

    /// The `files` part's answer to [`App::files_shown`].
    fn files_shown(&self, app: &App) -> Option<(String, String)> {
        None
    }

    /// The `tabs` part's answer to [`App::row_owner`].
    fn row_owner(&self, app: &App) -> Option<String> {
        None
    }

    /// The `tabs` part's answer to [`App::sheet_corner`].
    fn sheet_corner(&self, app: &App) -> Option<f32> {
        None
    }

    /// Whether this part's page has the window. Of several, the last in the
    /// registry is on top and alone gets the keys.
    fn cover(&self, app: &App) -> Option<Cover> {
        None
    }

    /// The link came up, first time or again.
    fn connected(&self, app: &mut App) {}

    /// The pointer moved, pressed or scrolled in this window. Here because Rune
    /// keeps one `on_window_pointer`, and base's is it: one set in [`Part::window`] is never called.
    fn pointer(&self, event: &WindowPointerEvent, handle: &AppHandle<App>) {}

    /// The window came to the front, or left it. Polls rest while it is away.
    fn focus(&self, focused: bool, app: &mut App, tx: &mut Tx) {}

    /// Pull requests were read again, or one was merged: what a part works out
    /// from them may have moved.
    fn pulls_read(&self, app: &mut App, tx: &mut Tx) {}

    /// The pull request a task was last seen with, kept for while its server is
    /// down. `None` where this part does not know.
    fn seen_pr(&self, item: &SessionIndexItem, app: &App) -> Option<Option<SeenPr>> {
        None
    }

    /// `server`'s `gh` login as last heard, `Some(None)` signed out.
    fn login_of(&self, server: &str, app: &App) -> Option<Option<String>> {
        None
    }

    /// One event from a server, after the store has folded it in, or one this
    /// machine raised with [`App::emit`]. `app.machines.from()` is whose it was.
    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {}

    /// The same, for a part that needs to know which server said it.
    fn event_from(&self, server: &str, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        self.event(name, payload, app, tx);
    }

    /// Any key, before the shortcuts and before whatever has the keyboard: for a
    /// menu or a recorder that takes a chord as its own (React's
    /// `stopPropagation`), and for a terminal, whose shell has Ctrl+W. Answer
    /// true to claim it. Everything else is [`Part::key`].
    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Whether what has the keyboard keeps this key from every shortcut, a digit
    /// row's included: a web page, which has ⇧Tab and ⌘+ of its own. It goes on
    /// to what is focused.
    fn keeps_key(&self, key: &KeyEvent, tx: &Tx) -> bool {
        false
    }

    /// The modifiers held have changed. None are, once the window loses focus.
    fn modifiers(&self, held: Mods, app: &mut App) {}

    /// A key nothing else took, every part and the app's own included: what a
    /// bare Escape falls back to.
    fn key_last(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Before each frame, with the window's clock in seconds, which a snapshot
    /// steps by hand. For what moves by itself: `tx.wake_after(Duration::ZERO)`
    /// asks for the next frame, a longer wait for a later one. Also where to act on
    /// what changed: it runs often, so compare first. Answer true to redraw.
    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// One of the store's own reads landed: a reconnect brings its lists and
    /// transcripts as replies, which are no event.
    fn landed(&self, read: &Read, app: &mut App, tx: &mut Tx) {}

    /// The pointer was let go, wherever it was, after what it pressed heard so.
    fn released(&self, app: &mut App, tx: &mut Tx) {}

    /// A key typed in a composer, before its editor reads it. Answer true to
    /// claim it, as an open menu does with the arrows and Enter.
    fn typing_key(&self, session: Option<&str>, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// A shortcut, which reaches the parts ahead of a focused field, or any
    /// other key no focused element took. Answer true to claim it. One left
    /// alone goes on to the field, so answer true only for what is on screen.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// A digit pressed under `row`'s modifiers, from 0. Never
    /// [`DigitRow::SessionJump`], which the app answers.
    fn digit(&self, row: DigitRow, slot: usize, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// The session rows in the order they are drawn, for the digits that jump
    /// to one. The sidebar's.
    fn jump_rows(&self, app: &App) -> Option<Vec<String>> {
        None
    }

    /// Another session is selected, or none is ([`App::selected`]).
    fn moved(&self, app: &mut App, tx: &mut Tx) {}

    /// Something panicked and was caught: drawing, which shows the crash screen,
    /// or a handler, which only loses what it was doing.
    fn crashed(&self, report: &PanicReport, app: &mut App) {}

    /// The app started over from the crash screen, and `init` has run. `before`
    /// has what this part held, for whatever [`Part::window`] set up: it is not
    /// called again.
    fn reloaded(&self, before: &mut App, app: &mut App) {}

    /// The app is about to end: put back what would outlive it, and save what must.
    /// Blocks the quit. It may yet run on, where Windows was shutting down and
    /// another app refused.
    /// Not `on_quit` in [`Part::window`], which would take every other part's away.
    fn quit(&self, app: &mut App) {}

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Takes what is half written to `session` out of its composer, for a bot
    /// moving to another server. `None` where the text is not this part's to take.
    fn take_unsent(&self, session: &str, app: &mut App, tx: &mut Tx) -> Option<Unsent> {
        None
    }

    /// Puts it in the bot's new chat, ahead of anything written there. Answer
    /// true to take it.
    fn put_unsent(&self, session: &str, unsent: &Unsent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Whether this build opens agents' pages itself, for the first hello: asked
    /// before `init`.
    fn browses(&self) -> bool {
        false
    }

    /// The server asks this app something, having been told it may with
    /// [`App::host`]. Hand back what is not this part's: a call nobody keeps is refused.
    fn host(&self, call: HostCall, app: &mut App, tx: &mut Tx) -> Option<HostCall> {
        Some(call)
    }

    /// Any part's call failed, before whoever made it hears so.
    fn call_failed(&self, call: &FailedCall, app: &mut App) {}
}
