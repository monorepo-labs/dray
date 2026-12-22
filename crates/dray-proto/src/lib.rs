//! The wire shape between the Dray app and the `dray` CLI.
//!
//! Compiled into both sides so the two cannot drift. That is the whole reason
//! this is a crate rather than a struct in each: a drifted request shape is not
//! reported anywhere — the server fails to parse, answers an error, and the
//! command simply stops working. Same failure the harness's own control
//! protocol is typed against.
//!
//! Deliberately thin: serde, and the one function that decides where to
//! connect. No tokio and no tauri, so the CLI links none of either.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub mod login;

/// Bumped when an old side would answer a new request *wrongly and silently* —
/// the server refuses a version it doesn't know rather than guessing at it.
///
/// Not simply "a field changed meaning", which was the earlier rule and is too
/// narrow. What matters is whether the default an old side falls back to is
/// detectable. An added optional field usually needs no bump: an old app that
/// ignores `model` runs the session on its own default, which is a session the
/// caller can see and judge. `from` is the other kind — an old app ignores it,
/// starts the worktree from `origin/<default>`, and answers *identically to a
/// success*, so a session spawned to review unpushed work reviews none of it
/// and reports back that everything looks fine. Wrong work that looks like
/// right work is what earns a bump.
///
/// Refusing costs every command, not just the new one — but that cost falls
/// where it is cheapest. A CLI behind the app is told to run `dray update` and
/// fixes itself in one step; an app behind the CLI cannot be fixed from here at
/// all, and that is exactly the direction a silent default does the most
/// damage in. See [`Envelope`] and the app's own `mismatch`, which names which
/// half is behind so the reader — usually an agent, reading it as tool output —
/// runs the cure that applies rather than the one that doesn't.
/// v7 added the draft requests, which an older app fails to parse — refused by
/// version instead, so the answer names which half to update. v8 added
/// `share`, for the same reason, and v9 the server requests. v10 added the
/// session verbs, listing shares across sessions, and `base` — a create or a
/// draft naming one goes out as v10, since an older app ignores the field and
/// starts the worktree at `origin/<default>` as if it had been honoured.
/// v11 added `set_remote_access`, which `dray server tunnel` sends now that
/// the server runs the tunnel itself. v12 added `on_machine`: an older app
/// cannot parse it, and one that could ignore the machine would run the
/// request here, a create meant for a VPS starting on the Mac as if it had
/// gone where it was sent. v13 added `add_video`, which an older app reads as a
/// broken CLI rather than as an app to update. v14 added `share_machines`, and
/// v15 the assistant verbs, v16 `dray login` and `dray logout`, v17 the
/// bot verbs, v18 `merge_card`, v19 `set_need`, v20 `react`, and v21
/// `add_image`, which an older app would turn into a one-frame video. v22
/// added `set_model`, which an older app reads as a broken CLI, and v23 the
/// routine verbs. v24 added `ask` on a bot send: an older app delivers the
/// message and passes no answer back, so the asking bot waits on nothing.
/// v25 added `detach_session`, which an older app reads as a broken CLI, and
/// v26 `attach_session`, v27 `issue_card`, v28 the secret verbs. v29 added
/// `permission_mode` on a create or a draft: an older app ignores it and runs
/// the session on its parent's stance, which answers like success. v30 added
/// `cancel_secret`, which an older app reads as a broken CLI, and v31 the
/// transcription verbs. v32 added `dray bot library`, for v30's reason.
/// v33 added `tailscale` on `set_remote_access`: an older app ignores it
/// and turns the relay on, a public address where a tailnet-only one was
/// asked for. v34 added `github_token`, a Dray Cloud machine's GitHub token
/// for git and `gh`, which an older server reads as a broken CLI. v35 added
/// `more` on a secret request: an older app ignores it and posts a card for
/// the first name alone, which answers like success. v36 added `size` on a
/// create: an older app ignores it and starts the default size, which answers
/// like success. v37 added `github_repo_token`, a bot's Cloud machine's token
/// for one repo, which an older server reads as a broken CLI. v38 added
/// `dray ask`, the questions an agent files for the reader (#1937). v39
/// added `dray bot memory`, for v30's reason. v40 added `dray session
/// message`, the text of a message a reply names by id (#2020). v41 added
/// `dray sandbox`, for v30's reason, and v42 `dray terminal`. v43 added
/// `dray sandbox base log`, which a v41 server reads as a broken CLI. v44
/// added `account` on a sandbox verb and `add` on its connect: an older
/// server ignores both and acts on its first account, which answers like
/// success. v45 added `tab` on a terminal step and `dray terminal list`: an
/// older server ignores the tab and acts on its one terminal, so a Ctrl-C
/// meant for "Terminal 2" lands in another one and answers like success.
/// v46 let `dray sandbox connect` and `disconnect` name any provider in
/// [`SANDBOX_PROVIDERS`]: an older server refuses all but Boat, naming Boat
/// as the only one there is. v47 added `dray plugin`, for v30's reason.
/// v48 added `sign_in` on a secret request: an older server ignores it and
/// posts a secret card asking the reader to paste a value, which answers like
/// success. v49 added `get_secret` and moved every secret request onto it
/// (#1876): a value now comes out of the vault through the server, never a
/// file, so an older CLI would tell the agent to `cat` a path that is no
/// longer there. v50 added `harness`, `model` and `effort` on a bot's create
/// (#2358): an older server ignores them and answers like success, and the
/// bot's first turn runs on another agent. v51 added `dray issue`'s tracker
/// verbs and `dray plugin check`, for v30's reason, and `keys` on an issue
/// card, which an older server ignores and refuses the card as naming no
/// issue.
pub const PROTOCOL_VERSION: u32 = 51;

/// Remote MCP (#863), held out of release builds until Dray accounts (#874)
/// land (#900). Gates `/mcp`, the assistant commands and the CLI's `assistant`
/// verbs; `REMOTE_MCP` in ServersSettings.tsx is its UI twin. MCP-HELD.md
/// says what else comes back with it.
pub const REMOTE_MCP: bool = cfg!(debug_assertions);

/// The oldest envelope the app still answers. Rises only when a shape is
/// *renamed*, never for an addition: v4 renamed `LinkIssues.identifiers` to
/// `issues`, so a v3 line parses on a newer app as "link nothing" — the silent
/// failure a bump exists to stop. Every bump since only added, so any v4+ line
/// means what it says; 6 is simply the oldest still in the wild.
pub const OLDEST_SPOKEN: u32 = 6;

/// Where the app listens, unless [`endpoint`] is overridden. One name in
/// every home: builds are kept apart by home, never by socket name.
pub const SOCKET_NAME: &str = "dray.sock";

/// A line longer than this is refused unread. The socket is `0600`, so this is
/// hygiene rather than a threat model — but a length-prefixed-by-newline
/// protocol with no cap is one malformed writer away from an allocation the
/// size of the sender's patience.
pub const MAX_LINE: u64 = 1024 * 1024;

/// One request, with the protocol version flattened alongside it so the server
/// can check the version before it decides what the rest of the line means.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u32,
    #[serde(flatten)]
    pub request: Request,
}

impl Envelope {
    pub fn new(request: Request) -> Self {
        Self {
            v: request.version(),
            request,
        }
    }
}

impl Request {
    /// The oldest version that carries this request whole. The CLI stamps that
    /// rather than its own, so an older app answers everything it understands
    /// and refuses only what it cannot — and that refusal still names the app
    /// as the half to update. No wildcard arm: a new variant has to say which.
    pub fn version(&self) -> u32 {
        match self {
            Request::SendToBot(send) if send.ask => 24,
            Request::CreateSession(create) if create.size.is_some() => 36,
            Request::CreateSession(create) if create.permission_mode.is_some() => 29,
            Request::CreateDraft(draft) if draft.permission_mode.is_some() => 29,
            Request::CreateSession(create) if create.base.is_some() => 10,
            Request::CreateDraft(draft) if draft.base.is_some() => 10,
            Request::CreateSession(_)
            | Request::ListSessions(_)
            | Request::SendMessage(_)
            | Request::LinkIssues(_)
            | Request::Browser(_) => 6,
            Request::CreateDraft(_)
            | Request::ListDrafts(_)
            | Request::RemoveDraft(_)
            | Request::StartDraft(_) => 7,
            Request::Share(_) => 8,
            Request::AddServer(_)
            | Request::ListServers
            | Request::RemoveServer(_)
            | Request::RenameServer(_)
            | Request::SetServerOn(_) => 9,
            Request::RenameSession(_)
            | Request::StopSession(_)
            | Request::SettleSession(_)
            | Request::SetAside(_)
            | Request::ListShares(_) => 10,
            Request::SetRemoteAccess(set) if set.tailscale.is_some() => 33,
            Request::SetRemoteAccess(_) => 11,
            // An older server here would drop what it cannot spell before forwarding.
            Request::OnMachine(on) => on.request.version().max(12),
            Request::AddVideo(_) => 13,
            Request::ShareMachines(_) => 14,
            Request::PairAssistant(_) | Request::ListAssistants | Request::RevokeAssistant(_) => 15,
            Request::Login | Request::LinkStatus | Request::Logout => 16,
            Request::CreateBot(create) if create.picks() => 50,
            Request::CreateBot(_)
            | Request::ListBots
            | Request::RenameBot(_)
            | Request::RemoveBot(_)
            | Request::SendToBot(_) => 17,
            Request::MergeCard(_) => 18,
            Request::SetNeed(_) => 19,
            Request::React(_) => 20,
            Request::AddImage(_) => 21,
            Request::SetModel(_) => 22,
            Request::AddRoutine(_)
            | Request::ListRoutines(_)
            | Request::SetRoutinePaused(_)
            | Request::RemoveRoutine(_)
            | Request::RunRoutine(_) => 23,
            Request::DetachSession(_) => 25,
            Request::AttachSession(_) => 26,
            Request::IssueCard(card) if !card.keys.is_empty() => 51,
            Request::IssueCard(_) => 27,
            Request::RequestSecret(_) | Request::GetSecret(_) => 49,
            Request::SecretPath(_) | Request::ListSecrets => 28,
            Request::CancelSecret(_) => 30,
            Request::ListTranscription
            | Request::DownloadTranscription(_)
            | Request::CancelTranscriptionDownload(_)
            | Request::DeleteTranscription(_)
            | Request::SelectTranscription(_) => 31,
            Request::AddLibraryItem(_) | Request::ListLibrary(_) | Request::RemoveLibraryItem(_) => 32,
            Request::GithubToken => 34,
            Request::GithubRepoToken(_) => 37,
            Request::AskQuestion(_) | Request::CloseQuestion(_) | Request::ListQuestions(_) => 38,
            Request::BotMemory(_) => 39,
            Request::ReadMessage(_) => 40,
            Request::Plugin(PluginRequest::Check { .. }) | Request::Tracker(_) => 51,
            Request::Plugin(_) => 47,
            Request::Sandbox(SandboxCall {
                verb: SandboxRequest::Connect { provider, .. } | SandboxRequest::Disconnect { provider },
                ..
            }) if !provider.trim().eq_ignore_ascii_case("boat") => 46,
            Request::Sandbox(call) if call.account.is_some() => 44,
            Request::Sandbox(SandboxCall { verb: SandboxRequest::Connect { add: true, .. }, .. }) => 44,
            Request::Sandbox(SandboxCall { verb: SandboxRequest::Log { .. }, .. }) => 43,
            Request::Sandbox(_) => 41,
            Request::Terminal(step) if step.tab.is_some() || matches!(step.action, TerminalAction::List) => 45,
            Request::Terminal(_) => 42,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    CreateSession(CreateSession),
    ListSessions(ListSessions),
    SendMessage(SendMessage),
    LinkIssues(LinkIssues),
    Browser(BrowserRequest),
    AddVideo(AddVideo),
    CreateDraft(CreateDraft),
    ListDrafts(ListSessions),
    RemoveDraft(DraftId),
    StartDraft(StartDraft),
    Share(ShareRequest),
    AddServer(AddServer),
    ListServers,
    RemoveServer(ServerRef),
    RenameServer(RenameServer),
    SetServerOn(SetServerOn),
    RenameSession(RenameSession),
    StopSession(SessionRef),
    SettleSession(SettleSession),
    SetAside(SetAside),
    ListShares(ListSessions),
    SetRemoteAccess(SetRemoteAccess),
    OnMachine(OnMachine),
    ShareMachines(ShareMachines),
    PairAssistant(PairAssistant),
    ListAssistants,
    RevokeAssistant(AssistantRef),
    /// Starts linking this server to an org at drayhq.com.
    Login,
    LinkStatus,
    Logout,
    CreateBot(CreateBot),
    ListBots,
    RenameBot(RenameBot),
    RemoveBot(BotRef),
    SendToBot(SendToBot),
    MergeCard(MergeCard),
    SetNeed(SetNeed),
    React(React),
    /// `dray image add`: [`AddVideo`]'s fields, filed as the picture it is.
    AddImage(AddVideo),
    SetModel(SetModel),
    AddRoutine(AddRoutine),
    ListRoutines(RoutineScope),
    SetRoutinePaused(SetRoutinePaused),
    RemoveRoutine(RoutineRef),
    RunRoutine(RoutineRef),
    /// Takes a task out of its parent, the sidebar's Detach from parent.
    DetachSession(SessionRef),
    /// Hands a task to a bot, the sidebar's Attach to bot: detach's reverse.
    AttachSession(AttachSession),
    IssueCard(IssueCard),
    RequestSecret(RequestSecret),
    SecretPath(SecretName),
    ListSecrets,
    CancelSecret(CancelSecret),
    /// `dray transcription`: this machine's speech-to-text models (#1731).
    /// Each answers [`Response::Transcription`], the list as it stands after.
    ListTranscription,
    /// Starts a download and answers at once; the CLI polls the list for its
    /// progress, so a dropped SSH session leaves it running.
    DownloadTranscription(TranscriptionModelRef),
    CancelTranscriptionDownload(TranscriptionModelRef),
    DeleteTranscription(TranscriptionModelRef),
    SelectTranscription(TranscriptionModelRef),
    /// `dray bot library`: what a bot files in its Library (#1741).
    AddLibraryItem(AddLibraryItem),
    ListLibrary(RoutineScope),
    RemoveLibraryItem(LibraryItemRef),
    /// `dray github token`: a Dray Cloud machine's token for its one repo,
    /// held in the server's memory alone (#1792). This machine only.
    GithubToken,
    /// `dray github token --repo`: a bot's Cloud machine's token for one repo
    /// of its org's, asked per repo (#1820). A task's machine answers its own
    /// repo's whatever is named. This machine only.
    GithubRepoToken(GithubRepoToken),
    /// `dray secret get`: a secret's value, read out of the vault by the
    /// server, for a grant the user's answer minted or a saved name agents
    /// may use without asking. This machine only.
    GetSecret(GetSecret),
    /// `dray ask "<question>"`: pinned in the reader's "Waiting on you" card
    /// until answered or dismissed.
    AskQuestion(AskQuestion),
    /// `dray ask done <id>`: the agent takes back one it no longer needs.
    CloseQuestion(QuestionRef),
    /// `dray ask ls`.
    ListQuestions(QuestionRef),
    /// `dray bot memory`: reads other bots' memory, here and on this org's
    /// other machines (#1967). Never writes. This machine only, since it
    /// reaches the others through this machine's own links.
    BotMemory(BotMemory),
    /// `dray session message <id>`: one message's text, for an agent told
    /// only the id of the message the reader replied to (#2020).
    ReadMessage(MessageRef),
    /// `dray sandbox`: what Settings › Sandboxes does — the provider's key,
    /// the sign-ins a base carries, and each project's base — so an agent can
    /// set one up as a person would (#2015).
    Sandbox(SandboxCall),
    /// `dray plugin`: installs, lists and removes plugins (#2256).
    Plugin(PluginRequest),
    /// `dray issue`'s verbs that read or write a tracker.
    Tracker(TrackerRequest),
    /// `dray terminal`: reads and drives the session's terminal (#1988).
    Terminal(TerminalRequest),
}

/// A message in a session's chat, by the id a reply names.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    pub session_id: String,
    pub id: String,
}

/// A step on one of a session's terminals. Like the browser, the session is
/// the address: an agent reaches its own terminals alone.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalRequest {
    pub session_id: String,
    pub action: TerminalAction,
    /// The tab by name, "Terminal 2", busy or not. None: the first idle one,
    /// or a new one where every one runs something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TerminalAction {
    /// The screen as drawn, or the last `lines` of scrollback and screen.
    Read {
        #[serde(default)]
        lines: Option<usize>,
    },
    /// Keystrokes, then Enter where `enter`.
    Type {
        text: String,
        #[serde(default)]
        enter: bool,
    },
    /// One named key: enter, tab, esc, an arrow, ctrl-c.
    Press { key: String },
    /// Types a command and Enter, then answers its output once it goes quiet.
    Run {
        command: String,
        #[serde(default)]
        timeout_ms: Option<u64>,
    },
    /// Waits for `text` on screen, or for new output to go quiet.
    Wait {
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        timeout_ms: Option<u64>,
    },
    /// Every terminal the session has, and whether each is idle or what runs in it.
    List,
}

/// One `dray sandbox` verb and the account it acts on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxCall {
    #[serde(flatten)]
    pub verb: SandboxRequest,
    /// An account by its id, its name or its label as the app draws them;
    /// none is the only one the server holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

impl From<SandboxRequest> for SandboxCall {
    fn from(verb: SandboxRequest) -> Self {
        SandboxCall { verb, account: None }
    }
}

/// One `dray sandbox` verb. Answered with [`Response::Sandbox`], whose data is
/// the server's own JSON for what the verb touched.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum SandboxRequest {
    /// Each provider, whether it is connected and as whom, the sign-ins, and
    /// every base in a line.
    Status,
    /// The key travels in the request, never argv: the CLI reads it from a
    /// file or stdin. `add` keeps it as another account on the provider.
    Connect {
        provider: String,
        key: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        add: bool,
    },
    Disconnect { provider: String },
    SignInStart { agent: String },
    SignInProgress,
    /// The code a sign-in page gave, which the agent's own login is waiting for.
    SignInCode { code: String },
    SignInCancel,
    /// One base whole: its setup, its last build's steps and failed apps.
    Show { repo: String },
    /// Reads the repo's setup off a checkout on this machine, else GitHub.
    /// `save` fills what the base's setup leaves empty and saves it.
    Detect { repo: String, save: bool },
    /// Changes what `change` names and keeps the rest. A base with no setup
    /// starts from what detection finds.
    Set { repo: String, change: SandboxSetupChange },
    /// Builds the base; `fresh` from the sign-ins rather than on the base there is.
    Build { repo: String, fresh: bool },
    Cancel { repo: String },
    Remove { repo: String },
    /// The full output a step of the last build failed with: `app` names a
    /// failed app by its path, none the first failed step.
    Log {
        repo: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
    },
}

/// Whether `dray plugin add`'s source is a git URL, the one shape both the
/// CLI and the server must read alike.
pub fn plugin_source_is_git(source: &str) -> bool {
    let s = source.trim();
    s.starts_with("https://") || s.starts_with("git@") || s.ends_with(".git")
}

/// One `dray plugin` verb (#2256). Answered with [`Response::Plugin`], the
/// server's own JSON for what it touched. The verbs name no kind: a sandbox
/// provider and an issue tracker ride the same lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum PluginRequest {
    /// Installs a plugin from `source`, read by its shape
    /// ([`plugin_source_is_git`], an absolute path, else a marketplace
    /// listing's name). One under the same id is replaced.
    Add { source: String },
    /// The plugins installed on the server.
    List,
    Remove { id: String },
    /// A marketplace listing (#2257), read fresh: who made it and where it
    /// comes from, which `add` shows before installing it.
    Listing { name: String },
    /// Runs a tracker plugin against the protocol's rules. `source` is a
    /// folder, or an installed one's id. With `fields` or a saved sign-in it
    /// asks the tracker too, and with `write_to` it makes one issue in that
    /// project, comments on it and closes it.
    Check {
        source: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        fields: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        write_to: Option<String>,
    },
}

/// One `dray issue` verb that asks a tracker (#1885), answered with
/// [`Response::Tracker`]. An issue is named as everywhere in Dray:
/// `jira:WEB-12`, `DRA-53`, `owner/repo#12`. `tracker` may stay out where one
/// alone is connected.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum TrackerRequest {
    /// Every tracker here, connected or not, with what each asks for.
    Trackers,
    Connect { id: String, fields: BTreeMap<String, String> },
    Disconnect { id: String },
    Projects {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tracker: Option<String>,
    },
    List(IssueList),
    View { issue: String },
    Create(IssueCreate),
    Comment { issue: String, body: String },
    /// Moves an issue to `status`, by its name, and sets its priority.
    Update {
        issue: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        priority: Option<String>,
    },
    /// Moves an issue to its tracker's first finished status.
    Close { issue: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueList {
    pub tracker: Option<String>,
    pub text: Option<String>,
    /// `assigned`, `created` or `all`.
    pub scope: Option<String>,
    pub closed: bool,
    /// A project by name, key or id; under GitHub, `owner/repo`.
    pub project: Option<String>,
    pub label: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueCreate {
    pub tracker: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub priority: Option<String>,
    pub labels: Vec<String>,
}

/// What `dray sandbox base set` changes; anything `None` stays.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxSetupChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<SandboxAppChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<SandboxEnvChange>,
}

/// An app by its path in the repo; one the setup lacks is added.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxAppChange {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<String>,
    #[serde(default)]
    pub remove: bool,
}

/// An env var: `value` sets it, `remove` drops it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxEnvChange {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default)]
    pub remove: bool,
}

/// What `dray bot memory` asks for. Bots on this machine are always looked
/// in; those on another machine only where both are linked to one org.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotMemory {
    /// The calling session, from `DRAY_SESSION_ID`: a bot's own memory is left
    /// out, since it looked there first.
    #[serde(default)]
    pub from_session_id: Option<String>,
    /// Words to look for, any of them, in each file's name and text. Empty
    /// lists every file with its description.
    #[serde(default)]
    pub query: String,
    /// Bots to look in, by name or id. Empty is every bot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bots: Vec<String>,
    /// One file to read whole, by its name in the memory folder of the one
    /// bot `bots` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// One bot's memory as `dray bot memory` answers it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotMemoryBot {
    pub id: String,
    pub name: String,
    /// The machine it runs on, by the name this machine gives it; `None` here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default)]
    pub files: Vec<BotMemoryFile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetSecret {
    /// A grant like `GH_TOKEN-3f2a…`, or a saved name.
    pub grant: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotMemoryFile {
    /// Its path inside the bot's memory folder.
    pub name: String,
    /// Its frontmatter `description`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The lines a search matched, a few at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// The whole file, for a read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepoToken {
    /// `owner/name`.
    pub repo: String,
}

/// A catalog model by id, like `parakeet-unified-en-0.6b`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionModelRef {
    pub model: String,
}

/// One catalog model as `dray transcription ls` lists it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionModelSummary {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    /// A phrase: "English", or "25 languages".
    pub languages: String,
    pub installed: bool,
    pub selected: bool,
    pub recommended: bool,
    /// Bytes so far, while a download runs.
    #[serde(default)]
    pub downloading: Option<u64>,
    /// Why the last download failed, until another starts.
    #[serde(default)]
    pub failed: Option<String>,
}

/// `dray session attach`: the task, and the bot by id or name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachSession {
    pub session_id: String,
    pub bot: String,
}

/// A session's model and effort, changed the way its composer's picker does:
/// recorded now, carried out by its next turn. Neither named only reads them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetModel {
    pub session_id: String,
    /// An alias the session's harness knows, like `fable` or `sonnet`.
    #[serde(default)]
    pub model: Option<String>,
    /// `low` … `ultra`. Absent keeps the session's level where the model has
    /// it, else takes the model's own default.
    #[serde(default)]
    pub effort: Option<String>,
}

/// A bot's routine (#972): `prompt` sent into its chat on a schedule. `every`,
/// `at` and `days` go as typed; the server reads them, so one parser decides.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRoutine {
    /// The bot's name or id; the calling bot where absent.
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub from_session_id: Option<String>,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub every: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub days: Option<String>,
    /// A shell command whose output must change before the bot is woken.
    #[serde(default)]
    pub check: Option<String>,
}

/// Whose routines: the bot named, else the calling bot's, else every bot's.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineScope {
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub from_session_id: Option<String>,
}

/// A routine by id, or by name among the calling bot's.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRef {
    pub routine: String,
    #[serde(default)]
    pub from_session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRoutinePaused {
    pub routine: String,
    pub paused: bool,
    #[serde(default)]
    pub from_session_id: Option<String>,
}

/// What the CLI is told about a routine. Times are RFC3339.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineSummary {
    pub id: String,
    /// The bot's name.
    pub bot: String,
    pub name: String,
    pub prompt: String,
    /// "Every 30m", "Weekdays at 09:00".
    pub schedule: String,
    #[serde(default)]
    pub check: Option<String>,
    pub paused: bool,
    #[serde(default)]
    pub next_run: Option<String>,
    /// How the last run ended: "silent", "replied: <first line>"…
    #[serde(default)]
    pub last_result: Option<String>,
    #[serde(default)]
    pub last_run: Option<String>,
}

/// A link or a file filed in a bot's Library. `target` is a URL, or a file's
/// absolute path on the bot's machine. Filing one already there retitles it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddLibraryItem {
    /// The bot's name or id; the calling bot where absent.
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub from_session_id: Option<String>,
    pub target: String,
    #[serde(default)]
    pub title: Option<String>,
}

/// A filed item by id, URL or path, in the bot named or else the calling
/// bot's Library.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemRef {
    pub item: String,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub from_session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemSummary {
    /// `None` for a file in `docs/`, which is listed rather than filed.
    #[serde(default)]
    pub id: Option<String>,
    /// The bot's name.
    pub bot: String,
    /// `doc`, `file` or `link`.
    pub kind: String,
    /// The URL or the path.
    pub target: String,
    #[serde(default)]
    pub title: Option<String>,
    /// RFC3339: when it was filed, or a doc's last change.
    pub added: String,
}

/// A merge card for a task's open pull request, posted into `session_id`'s
/// chat for the reader to land from there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeCard {
    /// The chat the card goes in: the calling session.
    pub session_id: String,
    /// The session whose branch carries the pull request.
    pub task_session_id: String,
}

/// A question the calling session needs the reader to answer.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskQuestion {
    pub session_id: String,
    pub question: String,
}

/// One of a session's open questions, or all of them where `id` is `None`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionRef {
    pub session_id: String,
    #[serde(default)]
    pub id: Option<String>,
}

/// An open question as `dray ask` prints it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionSummary {
    pub id: String,
    pub text: String,
    /// `filed`, `tool` or `detected`: how it got onto the card.
    pub source: String,
    pub asked_at: String,
}

/// What a bot's stalled task needs from the reader, one line drawn in the
/// bot's "Waiting on you" card. An empty `need` clears it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetNeed {
    pub session_id: String,
    pub need: String,
}

/// A card listing a repository's GitHub issues, posted into `session_id`'s
/// chat for the reader to open each one and approve it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueCard {
    /// The chat the card goes in: the calling session.
    pub session_id: String,
    /// `owner/name`, or a tracker plugin's id beside `keys`.
    pub repo: String,
    #[serde(default)]
    pub numbers: Vec<u64>,
    /// A tracker plugin's own keys, `WEB-12`, in place of numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// A short heading over the rows, like "Ready for review".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// An agent asking the user for a secret through a masked card in
/// `session_id`'s chat. The value never comes back on this wire: the answer
/// reaches the agent later as a message naming the file it was saved to.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSecret {
    /// The chat the card goes in: the calling session.
    pub session_id: String,
    /// What the agent calls it, like `GITHUB_TOKEN`, and the name "Save as"
    /// keeps it under.
    pub name: String,
    /// Further names asked in the same card, each still answered to its own
    /// file, like an account id beside its key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<String>,
    /// The card's heading, where it should differ from `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Why, in a sentence the user reads before pasting.
    pub reason: String,
    /// Where the user makes or finds one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `dray secret signin`: the card asks the reader to sign in at `url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignInAsk>,
}

/// What a sign-in card shows beside its link.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInAsk {
    /// The service, for "Sign in to GitHub".
    pub service: String,
    /// A device code the page asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The page shows a code the reader pastes back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paste: bool,
}

/// One name of a request naming several, as [`Response::SecretRequested`]
/// answers a single one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretAsked {
    pub name: String,
    #[serde(default)]
    pub replaced: bool,
    /// Before v49: the file a secret used without asking was in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Set where it went without a card: used without asking, and
    /// `dray secret get` takes this to read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
}

/// An agent withdrawing its own open secret card in `session_id`'s chat, by
/// name: asking again replaces a card, so a name has at most one open there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelSecret {
    /// The calling session: only its own cards are found.
    pub session_id: String,
    pub name: String,
}

/// A secret saved on this machine, by name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretName {
    pub name: String,
}

/// A saved secret as the CLI and Settings list it: never its value.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretSummary {
    pub name: String,
    /// When it was last saved, RFC 3339.
    pub modified: String,
    /// Agents get it without a card.
    #[serde(default)]
    pub always: bool,
}

/// A bot's emoji on the user's newest message in its chat, in place of a reply.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct React {
    /// The bot's chat: the calling session.
    pub session_id: String,
    /// 👀 ✅ 🎉 👍 👎 ❤️ 😂 😢, or the word for one: seen, done, celebrate,
    /// like, dislike, love, laugh, sad.
    pub emoji: String,
}

/// A new bot. Shape and hue are picked at random where absent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBot {
    pub name: String,
    /// One of the app's shape names: `round`, `cloud`, `ghost`…
    #[serde(default)]
    pub shape: Option<String>,
    /// Hue in degrees, 0–360: a colour with no name, and what an app from
    /// before colour names draws a named one with.
    #[serde(default)]
    pub hue: Option<f64>,
    /// One of the app's colour names, which wins over `hue`. No bump: an older
    /// app ignores it and draws the hue sent beside it, which the caller sees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// What its first chat runs on, spelled as [`CreateSession`] spells them.
    /// With any of the three named, the rest come from the calling session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The calling session, from `DRAY_SESSION_ID`, sent beside a pick alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
}

impl CreateBot {
    /// Whether it names what the bot's first chat runs on.
    pub fn picks(&self) -> bool {
        self.harness.is_some() || self.model.is_some() || self.effort.is_some()
    }
}

/// A bot by its name, matched without regard to case, or by its id.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRef {
    pub bot: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameBot {
    pub bot: String,
    pub name: String,
}

/// A message into a bot's chat, starting one where it has none. Without `ask`
/// nothing comes back on its own: the bot replies, if it wants to, with a send
/// of its own.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendToBot {
    pub bot: String,
    pub prompt: String,
    /// The calling session, from `DRAY_SESSION_ID`, as [`SendMessage`] has it.
    #[serde(default)]
    pub from_session_id: Option<String>,
    /// Wants an answer: the server passes the bot's reply, its turn's last
    /// words, back to the sending bot's chat once that turn ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask: bool,
}

/// What the CLI is told about a bot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotSummary {
    pub id: String,
    pub name: String,
    /// Its folder, where its chat runs.
    pub path: String,
    /// Its chat's current session, which `dray session send` also reaches.
    /// `None` until anyone has written to it.
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub hue: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// The first line of its `AGENTS.md`: what it is for, as other bots read it.
    /// Filled by `dray bot ls` alone, like the two below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Whether its chat is mid-turn.
    #[serde(default)]
    pub working: bool,
    /// Its unsettled tasks, at any depth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<BotTask>,
}

/// One of a bot's open tasks, as `dray bot ls` shows it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTask {
    pub session_id: String,
    pub title: String,
    /// The repo it works in, the grouping path, not its worktree.
    pub project_path: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub working: bool,
}

/// A pairing code for an assistant to sign in to this server's `/mcp` with.
/// Turns Remote access on, since an assistant's cloud reaches nothing else.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairAssistant {
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantRef {
    pub id: String,
}

/// The org a server is linked to at drayhq.com.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedOrg {
    pub name: String,
    pub slug: String,
    /// The site holding the link, drayhq.com outside testing.
    pub site: String,
}

/// An assistant signed in to `/mcp`, as `dray server assistant ls` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantSummary {
    pub id: String,
    pub name: String,
    /// `full` or `read`.
    pub access: String,
    pub created: String,
    pub last_used: String,
}

/// Whether a client holding this machine's token reaches every machine on its
/// list through it. Remembered; off until switched on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareMachines {
    pub on: bool,
}

/// Any other request, run on a machine the app connects to rather than here.
/// The app forwards it over its own connection to that server, so the CLI
/// never learns an address or a token.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnMachine {
    /// As `dray machine ls` names it, or `all` for a listing across every
    /// connected machine and this one.
    pub machine: String,
    pub request: Box<Request>,
}

/// Remote access on or off: the server's own listener behind a public
/// address that stays the same across restarts. Remembered, so the server
/// serves again whenever it starts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRemoteAccess {
    pub on: bool,
    /// Over Tailscale rather than Dray's relay, or the relay again; absent
    /// keeps the way it was picked last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<bool>,
}

/// The reader's own name for a session, locked against generated titles the
/// way a rename in the sidebar is.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameSession {
    pub session_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRef {
    pub session_id: String,
}

/// Settle or unsettle, the sidebar's own button. Settling is refused while a
/// turn runs; `delete_worktree` takes the tree too, whatever it holds — the
/// caller has asked first, since nothing on this side can. A session with no
/// tree of its own settles all the same, the answer's `note` saying so.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettleSession {
    pub session_id: String,
    pub settled: bool,
    #[serde(default)]
    pub delete_worktree: bool,
    /// The session making the call, which a settle must never stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetAside {
    pub session_id: String,
    pub aside: bool,
}

/// An empty `new_name` puts back the default, its host.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameServer {
    pub name: String,
    pub new_name: String,
}

/// Off keeps the row and its token; the app stops connecting. On, for a
/// server already on, is Try again, and answers once the attempt settles.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetServerOn {
    pub name: String,
    pub on: bool,
}

/// A server for the app's list, the same record Settings → Servers writes.
///
/// `token` is what tells the two kinds apart: present, `address` is a URL and
/// the token admits it; absent, `address` is the line the reader logs in with
/// and the token is read over that login, so none crosses this socket.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddServer {
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub token: Option<String>,
}

/// A server by its name, or by its id where two share a name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRef {
    pub name: String,
}

/// What the CLI is told about a server. No token, ever.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSummary {
    pub id: String,
    pub name: String,
    /// `ssh user@host` or the URL.
    pub address: String,
    /// `connected`, `connecting`, `disconnected` or `off`.
    pub status: String,
    /// Why the last connect failed.
    #[serde(default)]
    pub error: Option<String>,
    /// On a removal only: titles of its tasks last seen running, waiting on
    /// the reader or holding an unmerged PR, judged off the list this device
    /// kept, so the CLI can warn. Skipped empty, so every other answer is
    /// byte-identical to an older server's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished: Vec<String>,
    /// `macos`, `linux` or `windows`, as the machine last said; absent where
    /// it never said. A bot reads it to send work only a Mac can do to a Mac.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// `boat` or `cloud` for a sandbox, a throwaway Linux machine; absent for
    /// a machine the reader keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
}

/// A video on the machine serving the session, to be filed where that
/// session's chat can play it. `path` is absolute: the CLI resolves it, since
/// the server stands in another directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddVideo {
    pub session_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A public link to one of a session's dev servers, made where the server
/// runs. Only a port the session's own Browser tab lists can be shared.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareRequest {
    pub session_id: String,
    pub action: ShareAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum ShareAction {
    Start { port: u16 },
    Stop { port: u16 },
    List,
}

/// One live link.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedPort {
    pub port: u16,
    pub url: String,
    /// Whose dev server it is, for a listing across sessions. Empty from an
    /// app older than v10, which only ever listed one session's.
    #[serde(default)]
    pub session_id: String,
}

/// A task saved for later, the same thing ⌘S makes in the composer: a prompt
/// and the picks it will start with, and no session behind it yet.
///
/// The picks resolve exactly as [`CreateSession`]'s do — the caller's flag,
/// else the calling session's, else the app's default — so a draft an agent
/// leaves behind starts the way `dray new` would have.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDraft {
    pub prompt: String,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub harness: Option<String>,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub fast: Option<bool>,
    /// Where the worktree will start, as [`CreateSession::base`] reads it,
    /// resolved when the draft starts rather than now.
    #[serde(default)]
    pub base: Option<String>,
    /// Set by an app forwarding this to another machine where the caller named
    /// a branch or ref rather than a session, so the far side may work on that
    /// branch by name. Absent — an older app, or a session's branch — the far
    /// side forks it, as every forward did before, since a session's branch
    /// checked out by name would take commits onto the author's work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base_as_branch: bool,
    /// The stance it starts on, as [`CreateSession::permission_mode`] reads it.
    #[serde(default)]
    pub permission_mode: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftId {
    pub id: String,
}

/// Starts a draft as a session, which takes it off the draft list.
///
/// The worktree is the draft's own pick. One made by `dray draft new` always
/// has it on; one saved in the app has whatever the reader set, so running in
/// the main checkout only ever happens because a person asked for it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDraft {
    pub id: String,
    /// The session making the call, which the new session nests under — the
    /// same lineage `dray new` records, and the same depth cap.
    #[serde(default)]
    pub parent_session_id: Option<String>,
}

/// What the CLI is told about a draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSummary {
    pub id: String,
    pub prompt: String,
    pub project_path: String,
    pub harness: String,
    pub model: String,
    #[serde(default)]
    pub effort: Option<String>,
    /// Off only where a person saved it that way in the app.
    pub use_worktree: bool,
    pub created: String,
}

/// One step in a session's own browser — the tabs the app draws for it.
///
/// Every action lands on that session's active tab, so an agent can reach no
/// other session's pages by construction: there is no target id to guess, the
/// session is the address. The verbs follow agent-browser's, so an agent that
/// knows one knows the other.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRequest {
    pub session_id: String,
    pub action: BrowserAction,
}

/// How an element is named. `Target` is what the line carries — `@e12` from
/// the last snapshot, or a CSS selector; the rest are `find`'s locators,
/// matched the way a person reads the page rather than the way it is built.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Locator {
    Target { target: String },
    Role {
        role: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        exact: bool,
    },
    Text {
        text: String,
        #[serde(default)]
        exact: bool,
    },
    Label {
        label: String,
        #[serde(default)]
        exact: bool,
    },
    Placeholder {
        placeholder: String,
        #[serde(default)]
        exact: bool,
    },
    Alt {
        alt: String,
        #[serde(default)]
        exact: bool,
    },
    Title {
        title: String,
        #[serde(default)]
        exact: bool,
    },
    TestId { id: String },
    /// One of a selector's matches; `-1` is the last.
    Nth { selector: String, index: i64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Get {
    Text,
    Html,
    Value,
    Attr { name: String },
    Title,
    Url,
    Count,
    /// The bounding box, in viewport pixels.
    Box,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Visible,
    Enabled,
    Checked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BrowserAction {
    Open { url: String },
    Back,
    Forward,
    Reload,
    /// Close the active tab.
    Close,
    Tabs,
    TabNew {
        #[serde(default)]
        url: Option<String>,
    },
    TabSwitch { id: i32 },
    TabClose {
        #[serde(default)]
        id: Option<i32>,
    },
    /// Interactive elements and headings, each with a ref for the actions.
    Snapshot {
        #[serde(default)]
        interactive: bool,
        #[serde(default)]
        compact: bool,
        #[serde(default)]
        selector: Option<String>,
    },
    Click { at: Locator },
    DblClick { at: Locator },
    Focus { at: Locator },
    Hover { at: Locator },
    /// Keystrokes into an element, after whatever it holds.
    Type { at: Locator, text: String },
    /// Replace what an element holds.
    Fill { at: Locator, text: String },
    /// A key name (`Enter`, `Tab`, `Escape`, `ArrowDown`, `a`), with
    /// `Meta+`/`Ctrl+`/`Shift+`/`Alt+` prefixes.
    Press { key: String },
    Check { at: Locator },
    Uncheck { at: Locator },
    /// Pick an option by value or label.
    Select { at: Locator, value: String },
    /// `up`, `down`, `left`, `right` by `amount` pixels.
    Scroll { direction: String, amount: f64 },
    ScrollIntoView { at: Locator },
    Get {
        #[serde(flatten)]
        what: Get,
        #[serde(default)]
        at: Option<Locator>,
    },
    Is { what: Is, at: Locator },
    /// Whichever is set: a selector to appear, milliseconds, a URL fragment,
    /// visible text, or `load` for the page to finish loading.
    Wait {
        #[serde(default)]
        selector: Option<String>,
        #[serde(default)]
        ms: Option<u64>,
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        load: Option<String>,
    },
    /// PNG to `path`, which must sit under the session's checkout, or a file
    /// under `~/.dray/browser/shots`; `full` is the whole document rather
    /// than the viewport.
    Screenshot {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        full: bool,
    },
    /// Evaluate JavaScript in the page and answer its JSON value.
    Eval { js: String },
    /// What the page logged since last asked.
    Console,
    /// Errors alone, since last asked.
    Errors,
    SetViewport { width: u32, height: u32 },
    /// A device preset by name, as the pane's device bar lists them.
    SetDevice { name: String },
    /// Page zoom in percent, 100 being the page's own size. The same zoom
    /// the pane's ⌘= sets, so the reader sees it and captures carry it.
    Zoom { percent: u32 },
    /// Start recording the active tab, at the size `screenshot` uses.
    RecordStart,
    /// Stop recording and answer the MP4's path, named after `name` where
    /// one is given.
    RecordStop {
        #[serde(default)]
        name: Option<String>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSession {
    pub prompt: String,
    /// The repo the session runs in — the main worktree, which the CLI fills
    /// from `git worktree list` when `--project` is absent, so a call from a
    /// terminal lands in the repo it was made from and a call from inside a
    /// linked worktree still names the repo rather than that tree. `None` falls
    /// back to the parent session's project, and with neither the server
    /// refuses.
    #[serde(default)]
    pub project_path: Option<String>,
    /// `None` inherits the parent session's model, or the app's default with no
    /// parent. A bare alias (`opus`), matching what the composer stores.
    #[serde(default)]
    pub model: Option<String>,
    /// `low`..`max`. `None` inherits the parent's, and failing that the model's
    /// own default — which the app resolves, since a model with no effort
    /// levels must be sent none at all.
    #[serde(default)]
    pub effort: Option<String>,
    /// `claude_code`, `codex`, `pi`, `fx` or `grok`. `None` inherits the
    /// parent's, and defaults to Claude Code with no parent.
    #[serde(default)]
    pub harness: Option<String>,
    /// The session whose agent is making this call, from `DRAY_SESSION_ID`.
    /// Absent for a call from the user's own terminal, which is ordinary.
    #[serde(default)]
    pub parent_session_id: Option<String>,
    /// Where the new session's worktree starts from: a session id, a branch, or
    /// any git ref. `None` is the ordinary case and means `origin/<default>`,
    /// which is what the harness would have picked on its own.
    ///
    /// A session id is resolved to the branch that session's work lands on, and
    /// that resolution is the app's — the CLI has no index to read and no
    /// business learning how a session's branch is named.
    ///
    /// `from` is its name before v10, still read from an older CLI.
    #[serde(default, alias = "from")]
    pub base: Option<String>,
    /// Set by an app forwarding this to another machine where the caller named
    /// a branch or ref rather than a session, so the far side may work on that
    /// branch by name. Absent — an older app, or a session's branch — the far
    /// side forks it, as every forward did before, since a session's branch
    /// checked out by name would take commits onto the author's work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base_as_branch: bool,
    /// The session's title, set and locked at creation, so none is generated.
    /// An older app ignores it and generates one, which the caller can see.
    #[serde(default)]
    pub title: Option<String>,
    /// Issue identifiers (`DRA-53`) the new session's work is against.
    ///
    /// Resolved by the app, not here: the CLI holds no key and has no business
    /// learning what a tracker is. Each one becomes a link on the session and a
    /// line in the prompt — identifier and title, nothing more, since the agent
    /// has the tracker's own MCP server for the rest.
    #[serde(default)]
    pub issues: Vec<String>,
    /// Whether the session runs at its harness's faster, dearer tier.
    ///
    /// `None` inherits the parent's, and only within one harness — the same
    /// boundary `model` and `effort` stop at, for a nearer reason: a `true`
    /// carried from a Claude parent onto a Codex child turns on a paid tier on
    /// a different vendor's account, which is not what inheriting "run this one
    /// like me" can be taken to mean.
    ///
    /// **This is what earns the v6 bump.** An old app ignores the field and
    /// runs the session at ordinary speed — which answers *identically to a
    /// success*, since nothing in the transcript says which tier served it. An
    /// agent told to fan a deadline out fast would read every session back as
    /// fine and none of them would have been.
    #[serde(default)]
    pub fast: Option<bool>,
    /// Keep the session out of the sidebar; it shows in its parent's crew
    /// alone. Needs a parent, since without one no crew can draw it.
    ///
    /// No protocol bump: an old app ignores it and lists the session, which
    /// the reader can see, and [`SessionSummary::hidden`] comes back `false`
    /// so the CLI can say so.
    #[serde(default)]
    pub hidden: bool,
    /// Run in the project folder as it is, with no worktree or branch: a
    /// repo's own checkout, or a folder that is no repo at all. For work that
    /// changes no repo, such as setting up a machine.
    ///
    /// No protocol bump, as with `hidden`: an old app ignores it and makes a
    /// worktree, which [`SessionSummary::worktree_name`] shows the CLI.
    #[serde(default)]
    pub no_worktree: bool,
    /// Run in a fresh scratch folder of the machine's own, with no project,
    /// repo or worktree (#1853). For research, planning and drafting.
    ///
    /// No protocol bump, as with `no_worktree`: an old app ignores it and runs
    /// in the caller's project, which [`SessionSummary::cwd`] shows the CLI.
    #[serde(default)]
    pub no_project: bool,
    /// `auto`, `manual`, `plan` or `bypassPermissions`. `None` inherits the
    /// parent's stance, except under a bot, whose tasks start on Auto whatever
    /// its chat runs on. A string, since the CLI has no use for the enum.
    #[serde(default)]
    pub permission_mode: Option<String>,
    /// A machine's size by its spec (`8cpu-16gb`), with `--machine cloud` or
    /// a sandbox provider (`boat`) alone. `None` takes the provider's
    /// default on a sandbox, Settings › Cloud's bot size on Cloud.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

/// Tagging a session that already exists — or untagging it.
///
/// One request with a flag rather than two, because the halves differ by a
/// single word and every field is otherwise the same.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkIssues {
    pub session_id: String,
    pub issues: Vec<IssueInput>,
    /// Remove these links instead of adding them. Only `identifier` is read.
    #[serde(default)]
    pub unlink: bool,
}

/// One issue to tag a session with, as the caller already knows it.
///
/// **The app writes this down and asks the tracker nothing.** A link is a local
/// record — this session is about that work — and making it depend on a
/// reachable tracker meant a link could fail for reasons that have nothing to
/// do with what it records. The caller is an agent that has just read the issue
/// through the tracker's own MCP server, so it has the title and the URL in
/// hand; asking a second system for what the caller already holds is a round
/// trip that can only introduce a way to fail.
///
/// `title` and `url` are optional because a bare identifier is still a usable
/// link: the tag reads `#DRA-53` with no title after it, and stays plain text
/// rather than becoming a link to nowhere.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueInput {
    /// As a person writes it; case is the app's to normalize.
    pub identifier: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// A prompt sent into a session that already exists.
///
/// Both directions on purpose: a spawned session reporting a summary back to
/// its parent and a parent handing a child extra context are the same
/// operation, so there is one command rather than a reply channel and a
/// separate send.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessage {
    pub session_id: String,
    pub prompt: String,
    /// Who is sending, for the line the receiving agent actually reads. Absent
    /// from a terminal call, where the message is the user's own.
    #[serde(default)]
    pub from_session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSessions {
    /// Every project rather than just the one this call resolves to.
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub parent_session_id: Option<String>,
}

/// Tagged rather than an `ok` boolean beside a bag of optional payloads: the
/// three answers carry disjoint fields, and a struct that can hold all of them
/// at once can also hold none of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Created {
        session: SessionSummary,
        /// What `from` resolved to, echoed back because the caller asked with a
        /// string and the answer is a branch: `--from <session-id>` names a
        /// session, and only the app can say which branch that session's work
        /// is on. `None` for an ordinary create, which starts where the harness
        /// would have started it anyway.
        ///
        /// Not a compatibility signal. It was one before [`PROTOCOL_VERSION`]
        /// was bumped for `from` — its absence stood in for "this app is too
        /// old to honour the flag" — and the bump is what made that job
        /// unreachable: such an app now refuses the envelope before it ever
        /// reads the request.
        #[serde(default)]
        base_ref: Option<String>,
        /// Said to a bot's task starting in a project where another bot has
        /// open tasks: who, and which, so the bot checks before it overlaps.
        /// Also a `permission_mode` the caller's own stance lowered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    Listed {
        sessions: Vec<SessionSummary>,
        /// `--machine all`'s machines that listed nothing, each as "name: why",
        /// since one missing is otherwise read as holding no sessions.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        unanswered: Vec<String>,
    },
    /// A draft written, or one taken off the list — the answer to
    /// `CreateDraft` and `RemoveDraft` alike.
    Draft {
        draft: DraftSummary,
        /// A `permission_mode` the caller's own stance lowered, said so the
        /// agent does not believe the draft runs on what it asked for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    Drafts { drafts: Vec<DraftSummary> },
    /// The calling session's open questions after the change: the one just
    /// filed first for `AskQuestion`.
    Questions { questions: Vec<QuestionSummary> },
    /// Every issue the session carries *after* the change, so the caller sees
    /// the result rather than a diff it has to apply to what it believed.
    Linked { issues: Vec<IssueLink> },
    /// `queued` when the target had a turn in flight, so the prompt is held
    /// until it reaches a boundary rather than being dropped or interrupting.
    Sent { queued: bool },
    /// What a browser action answers: `output` as text for the agent to
    /// read, `data` the same answer for `--json`.
    Browser { output: String, data: serde_json::Value },
    /// What a terminal step answers: the screen or a command's output.
    /// `tab` names the terminal it acted on; an older server sends none.
    Terminal {
        output: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab: Option<String>,
    },
    /// Where a video landed, the path the chat plays.
    Video { path: String },
    /// The pull request a merge card was posted for, and the task's title.
    MergeCard { number: u64, url: String, title: String },
    /// The emoji a reaction put on the user's message.
    Reacted { emoji: String },
    /// The issues an issue card lists, as `#number title`, in its order.
    IssueCard { issues: Vec<String> },
    /// A secret card is up. `replaced` names an open card for the same name
    /// that this one closed.
    SecretRequested {
        request_id: String,
        name: String,
        #[serde(default)]
        replaced: bool,
        /// Before v49: the file of a saved secret that was always allowed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// Set where no card went up: the saved secret is always allowed,
        /// and `dray secret get` takes this to read it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grant: Option<String>,
        /// The card went to the bot's chat on another machine, whose
        /// secrets this task uses.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bot: bool,
        /// The vault here is locked: an Unlock vault card went up instead,
        /// and the ask goes ahead once it is unlocked.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        locked: bool,
    },
    /// A request naming several: each name's own answer, in the order asked.
    /// Those without a `grant` share one card.
    SecretsRequested {
        secrets: Vec<SecretAsked>,
        /// The card went to the bot's chat on another machine.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bot: bool,
        /// The vault here is locked: an Unlock vault card went up instead.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        locked: bool,
    },
    /// A secret's value, for `dray secret get` alone.
    SecretValue { value: String },
    /// `withdrawn` is false where no card for `name` was open in that chat:
    /// answered, declined, withdrawn already, or never asked there.
    SecretCancelled { name: String, withdrawn: bool },
    /// Where a saved secret's file is on this machine.
    SecretPath { name: String, path: String },
    /// `expires_at` is unix seconds; the server answers one with ten minutes
    /// or more left.
    GithubToken { token: String, expires_at: u64 },
    Secrets { secrets: Vec<SecretSummary> },
    /// The model and effort a session runs its next turn on, by label.
    /// `changed` is false for a read, or a pick it already had.
    Model { session: SessionSummary, model: String, effort: Option<String>, changed: bool },
    /// The session's live links after the change, whichever verb asked.
    Shared { shares: Vec<SharedPort> },
    /// The session a verb acted on, as it stands after. `note` is a line for
    /// the caller about what the verb skipped, like a settle's
    /// `--delete-worktree` on a session with no tree to delete.
    Session {
        session: SessionSummary,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The server a verb acted on, as it stands after — or as it stood, for
    /// one taken off the list.
    Server { server: ServerSummary },
    Servers { servers: Vec<ServerSummary> },
    /// Remote access as it stands after the switch. The address arrives in
    /// [`TUNNEL_URL_FILE`] once the relay has it, which a first start can
    /// take a minute over.
    RemoteAccess { on: bool },
    /// Sharing as it stands after the switch, and the machines it reaches by
    /// name: none while off.
    MachinesShared { on: bool, machines: Vec<String> },
    /// What to paste into the assistant, and the code its sign-in page asks
    /// for, good once for `expires_in_secs`.
    AssistantPairing { url: String, code: String, expires_in_secs: u64, read_only: bool },
    /// Every assistant signed in, after the change for a revoke.
    Assistants { assistants: Vec<AssistantSummary> },
    /// A link code waiting for approval at `url`, or at `short_url` typed.
    LinkPending { url: String, short_url: String, code: String, expires_in_secs: u64 },
    /// Where the link stands. `pending` while a code waits; `error` says why
    /// the last one ended without linking.
    LinkStatus { linked: Option<LinkedOrg>, pending: bool, error: Option<String> },
    /// `warning` is set where drayhq.com couldn't be told.
    Unlinked { org: LinkedOrg, warning: Option<String> },
    /// The bot a verb acted on, as it stands after — or as it stood, for one
    /// removed.
    Bot { bot: BotSummary },
    Bots { bots: Vec<BotSummary> },
    /// A message into a bot's chat, naming the bot it reached: the sender
    /// may have used a name the bot has since dropped.
    BotSent { bot: BotSummary, queued: bool },
    /// The routine a verb acted on, as it stands after — or as it stood, for
    /// one removed.
    Routine { routine: RoutineSummary },
    Routines { routines: Vec<RoutineSummary> },
    /// The link a verb acted on, as it stands after — or as it stood, for one
    /// removed.
    LibraryItem { item: LibraryItemSummary },
    LibraryItems { items: Vec<LibraryItemSummary> },
    /// `unsupported` says why this machine's CPU cannot run a model at all.
    Transcription { models: Vec<TranscriptionModelSummary>, unsupported: Option<String> },
    /// What `dray bot memory` found. `skipped` names each machine not looked
    /// on and why: another org, unlinked, or no answer.
    BotMemory { bots: Vec<BotMemoryBot>, skipped: Vec<String> },
    /// What `dray session message` read.
    Message { text: String },
    /// What a `dray sandbox` verb touched, as the server's own JSON for it.
    Sandbox { data: serde_json::Value },
    /// What a `dray plugin` verb touched, as the server's own JSON for it.
    Plugin { data: serde_json::Value },
    /// What a `dray issue` tracker verb read or wrote, as the server's JSON.
    Tracker { data: serde_json::Value },
    Error { message: String },
}

impl Response {
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }
}

/// What the CLI is told about a session. A deliberate subset of the app's own
/// `SessionIndexItem`: that type carries ts-rs derives and the app's model and
/// permission enums, none of which the CLI has any use for, and every field
/// named here is one the server has to keep answering.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub session_id: String,
    pub title: String,
    /// Where the agent runs — the worktree for a worktree session, so this is
    /// the directory a reader would `cd` into.
    pub cwd: String,
    pub project_path: String,
    pub branch: Option<String>,
    pub worktree_name: Option<String>,
    /// Runs in a worktree of its own, still on disk: what `settle
    /// --delete-worktree` would delete. `None` from a server that predates it,
    /// which is "unknown", never "no".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_worktree: Option<bool>,
    /// `idle`, `in_progress` or `completed`, as the app's own index spells them.
    pub status: String,
    pub modified: String,
    /// Which session created this one, so a caller can answer "who spawned
    /// that" without reading the app's own index. Absent for a session started
    /// from the composer or from a terminal, and for one since detached.
    #[serde(default)]
    pub parent_session_id: Option<String>,
    /// Out of the sidebar, in its parent's crew alone. Absent from an app that
    /// predates the flag, which reads as `false` — the truth there.
    #[serde(default)]
    pub hidden: bool,
    /// The machine the session runs on, where that is not the one answering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// That machine did not answer, so the change is held on this one and
    /// written there once it does. Nothing but the id and machine is known then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

/// One issue a session is tagged with, as the CLI prints it.
///
/// A deliberate subset of the app's own `IssueRef`, for [`SessionSummary`]'s
/// reason: that type carries ts-rs derives and a tracker enum, neither of which
/// this side has any use for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLink {
    pub identifier: String,
    pub title: String,
    pub url: String,
}

/// Where to reach the app: `DRAY_ENDPOINT` if set, else the socket under the
/// app's own directory.
///
/// The env var is what lets this survive the app moving to a server — a cloud
/// build hands the child an HTTPS URL instead, and nothing above this function
/// knows the difference.
pub fn endpoint() -> Option<String> {
    if let Ok(value) = std::env::var("DRAY_ENDPOINT") {
        if !value.is_empty() {
            return Some(value);
        }
    }

    Some(socket_path()?.to_string_lossy().into_owned())
}

/// The socket the app listens on: `dray.sock` in `DRAY_HOME` where that is
/// set, `~/.dray` otherwise. Resolved through `std::env::home_dir`, the same
/// call the app's own `get_home_app_dir` makes when it creates the directory.
///
/// `DRAY_HOME` is read because the server moves its socket with its data: with
/// it ignored, `dray session ls` beside a server on a home of its own asked
/// whatever was listening in `~/.dray` instead, while `dray server tunnel`
/// asked the right one.
///
/// A dev build's home is not guessed at: `dray` typed in a terminal means the
/// app the reader installed, and a dev app hands its own children
/// `DRAY_ENDPOINT` rather than leaving them to work out which build spawned
/// them.
pub fn socket_path() -> Option<PathBuf> {
    let home = match std::env::var_os("DRAY_HOME").filter(|home| !home.is_empty()) {
        Some(home) => PathBuf::from(home),
        None => std::env::home_dir()?.join(".dray"),
    };
    Some(home.join(SOCKET_NAME))
}

/// The named pipe that stands in for `socket` on Windows, where tokio serves
/// no unix sockets. Derived from the path, so each home keeps a channel of its
/// own and `DRAY_ENDPOINT` stays a path on every platform. A pipe name passes
/// through as it is.
pub fn pipe_name(socket: &str) -> String {
    const PREFIX: &str = r"\\.\pipe\";
    if socket.starts_with(PREFIX) {
        return socket.to_string();
    }
    // FNV-1a over the path as Windows compares it: either slash, any case.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in socket.replace('/', "\\").to_lowercase().bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{PREFIX}dray-{hash:016x}")
}

/// One request or response as it goes on the wire. Newline-delimited JSON, the
/// same framing the harness pipe uses, so no second convention enters either
/// codebase.
pub fn encode_line<T: Serialize>(value: &T) -> serde_json::Result<String> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');
    Ok(line)
}

/// An agent CLI as `dray setup` installs it. Not wire, but this is the one
/// crate both sides compile, and the app's `Harness::install_command`,
/// `docs_url` and `login_command` are pinned to it by a test there.
pub struct Agent {
    /// `Harness::wire_name`, and what `dray setup --install` takes.
    pub id: &'static str,
    pub name: &'static str,
    pub bin: &'static str,
    pub install: &'static str,
    /// The vendor's PowerShell installer, run on Windows in place of
    /// `install`, whose `install.sh` Git Bash cannot stand in for. Empty where
    /// the vendor publishes none, and then `docs` is the way.
    pub install_windows: &'static str,
    pub docs: &'static str,
    pub login: &'static str,
}

pub const AGENTS: [Agent; 8] = [
    Agent {
        id: "claude_code",
        name: "Claude Code",
        bin: "claude",
        install: "curl -fsSL https://claude.ai/install.sh | bash",
        install_windows: "irm https://claude.ai/install.ps1 | iex",
        docs: "https://code.claude.com/docs/en/quickstart",
        login: "claude auth login",
    },
    Agent {
        id: "codex",
        name: "Codex",
        bin: "codex",
        install: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        install_windows: "irm https://chatgpt.com/codex/install.ps1 | iex",
        docs: "https://learn.chatgpt.com/docs/codex/cli",
        login: "codex login",
    },
    Agent {
        id: "pi",
        name: "pi",
        bin: "pi",
        install: "curl -fsSL https://pi.dev/install.sh | sh",
        install_windows: "irm https://pi.dev/install.ps1 | iex",
        docs: "https://pi.dev/docs/latest",
        login: "pi",
    },
    Agent {
        id: "omp",
        name: "omp",
        bin: "omp",
        install: "curl -fsSL https://omp.sh/install | sh",
        install_windows: "irm https://omp.sh/install.ps1 | iex",
        docs: "https://github.com/can1357/oh-my-pi#install",
        login: "omp login",
    },
    Agent {
        id: "fx",
        name: "fx",
        bin: "fx",
        install: "curl -fsSL https://fx.sh/setup.sh | bash",
        install_windows: "",
        docs: "https://fx.sh/docs/getting-started/installation",
        login: "fx login",
    },
    Agent {
        id: "grok",
        name: "Grok Build",
        bin: "grok",
        install: "curl -fsSL https://x.ai/cli/install.sh | bash",
        install_windows: "irm https://x.ai/cli/install.ps1 | iex",
        docs: "https://docs.x.ai/build/quickstart",
        login: "grok login",
    },
    Agent {
        id: "opencode",
        name: "OpenCode",
        bin: "opencode",
        install: "curl -fsSL https://opencode.ai/v2/install | bash",
        install_windows: "",
        docs: "https://opencode.ai/docs/",
        login: "opencode auth login",
    },
    Agent {
        id: "antigravity",
        name: "Antigravity",
        bin: "agy",
        install: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        install_windows: "irm https://antigravity.google/cli/install.ps1 | iex",
        docs: "https://antigravity.google/docs/cli/overview",
        login: "agy",
    },
];

/// A sandbox provider as `dray sandbox` names it. Not wire either: the CLI
/// reads its help off this, and the app's `Provider` is pinned to it by a test.
pub struct SandboxProvider {
    /// `Provider::id`, what `dray sandbox connect` takes.
    pub id: &'static str,
    pub name: &'static str,
}

pub const SANDBOX_PROVIDERS: [SandboxProvider; 4] = [
    SandboxProvider { id: "boat", name: "Boat" },
    SandboxProvider { id: "instabox", name: "Instabox" },
    SandboxProvider { id: "agent37", name: "Agent37" },
    SandboxProvider { id: "e2b", name: "E2B" },
];

/// The port `dray-serve` listens on unless told otherwise.
pub const SERVE_PORT: u16 = 7317;

/// The file in the Dray directory holding the server's Remote access
/// address while it is on: what an SSH login reads, and the one origin the
/// server lets through besides its own.
pub const TUNNEL_URL_FILE: &str = "tunnel-url";

/// Set on a `dray-serve` that `dray server start` ran detached, where no
/// systemd runs: nothing brings it back after a restart for an update, so it
/// starts its own successor, as a Windows one does.
pub const SELF_RESTART_ENV: &str = "DRAY_SELF_RESTART";

/// What a pairing QR encodes, for the phone to add this server by: the
/// address, the token and a name, as `dray://connect?…`. The iOS app
/// registers the scheme, so the system Camera opens it too.
pub fn pair_link(url: &str, token: &str, name: &str) -> String {
    let url = url.replacen("https://", "wss://", 1);
    format!("dray://connect?url={}&token={}&name={}", encode(&url), encode(token), encode(name))
}

/// The name a pairing link offers the phone: a Mac's own name from Sharing,
/// else the host name. Spawns, so keep it off an async runtime's threads.
pub fn machine_name() -> String {
    let (cmd, args): (&str, &[&str]) =
        if cfg!(target_os = "macos") { ("scutil", &["--get", "ComputerName"]) } else { ("hostname", &[]) };
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Dray server".into())
}

/// The name a pairing link offers for the server whose home is `home`:
/// "Cloud" on the Dray Cloud bots machine, which the apps list by that name
/// and whose host name means nothing to the reader, else [`machine_name`].
/// The control plane marks that machine with `kind: "bot"` in `cloud.json`.
pub fn pair_name(home: &std::path::Path) -> String {
    let bot = std::fs::read_to_string(home.join("cloud.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|c| c.get("kind").and_then(|k| k.as_str()) == Some("bot"));
    if bot {
        "Cloud".into()
    } else {
        machine_name()
    }
}

/// Percent-encodes everything but RFC 3986's unreserved set.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The folder under a Dray home that holds every task with no project (#1853).
pub const SCRATCH_DIR: &str = "scratch";

/// Whether `path` is a task's scratch folder: `scratch/<YYYY-MM-DD>-…-<6 hex>`.
/// Nothing on the index marks a projectless task, so this is how every reader
/// knows one; `isScratchPath` in the app's `scratch.ts` is the same rule.
pub fn is_scratch_path(path: &str) -> bool {
    let mut parts = path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']);
    let (Some(name), Some(parent)) = (parts.next(), parts.next()) else {
        return false;
    };
    let bytes = name.as_bytes();
    let dated = bytes.len() >= 17
        && bytes[..11].iter().enumerate().all(|(i, b)| match i {
            4 | 7 | 10 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
    dated && parent == SCRATCH_DIR && {
        let tail = &bytes[bytes.len() - 7..];
        tail[0] == b'-' && tail[1..].iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// How each package manager installs git, the first one found winning. The
/// app shows the same line to copy where `dray setup` would print it, so the
/// two are one table.
pub const GIT_INSTALLS: [(&str, &str); 6] = [
    ("apt-get", "apt-get update && apt-get install -y git"),
    ("dnf", "dnf install -y git"),
    ("yum", "yum install -y git"),
    ("apk", "apk add git"),
    ("pacman", "pacman -S --noconfirm git"),
    ("zypper", "zypper install -y git"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_scratch_folder_reads_as_one() {
        assert!(is_scratch_path("/Users/me/.dray/scratch/2026-12-07-notes-a1b2c3"));
        assert!(is_scratch_path("/Users/me/.dray/scratch/2026-12-07-a1b2c3/"));
        assert!(is_scratch_path(r"C:\Users\me\.dray\scratch\2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch_path("/Users/me/.dray/scratch"));
        assert!(!is_scratch_path("/Users/me/code/scratch/notes"));
        assert!(!is_scratch_path("/Users/me/code/2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch_path("/Users/me/.dray/scratch/2026-12-07-notes-a1b2cz"));
        assert!(!is_scratch_path("/Users/me/.dray/scratch/2026-12-07-notes-a1b2c3/sub"));
    }

    /// A settle's note and a row's `ownWorktree` are both new: an older
    /// server's answer, holding neither, still parses, and reads "unknown".
    #[test]
    fn a_session_answer_without_note_or_own_worktree_parses() {
        let old = r#"{"status":"session","session":{"sessionId":"s","title":"t","cwd":"/p","projectPath":"/p",
            "branch":null,"worktreeName":null,"status":"idle","modified":"m"}}"#;
        let Response::Session { session, note } = serde_json::from_str(old).unwrap() else { panic!() };
        assert_eq!((session.own_worktree, note), (None, None));

        let new = Response::Session { session: SessionSummary { own_worktree: Some(false), ..session }, note: None };
        let wire = serde_json::to_value(&new).unwrap();
        assert_eq!(wire["session"]["ownWorktree"], false);
        assert!(wire.get("note").is_none());
    }

    #[test]
    fn pair_link_encodes_every_part() {
        assert_eq!(
            pair_link("https://a.example.com", "ab12", "Yogesh's Mac"),
            "dray://connect?url=wss%3A%2F%2Fa.example.com&token=ab12&name=Yogesh%27s%20Mac"
        );
    }

    #[test]
    fn pair_name_says_cloud_on_the_bots_machine() {
        let home = std::env::temp_dir().join(format!("dray-pair-name-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(pair_name(&home), machine_name(), "no cloud.json");
        std::fs::write(home.join("cloud.json"), r#"{"url":"u","secret":"s","kind":"task"}"#).unwrap();
        assert_eq!(pair_name(&home), machine_name(), "a task's machine");
        std::fs::write(home.join("cloud.json"), r#"{"url":"u","secret":"s","kind":"bot"}"#).unwrap();
        assert_eq!(pair_name(&home), "Cloud");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Deliberately a v1 line, and that is half the point: an envelope from a
    /// version we no longer speak still has to *parse*, or the app answers
    /// "could not parse the request" where it should be answering "run
    /// `dray update`". The version check is a layer above this, not a way in.
    #[test]
    fn absent_optionals_parse_as_none() {
        let envelope: Envelope =
            serde_json::from_str(r#"{"v":1,"cmd":"create_session","prompt":"hi"}"#).unwrap();
        assert_ne!(envelope.v, PROTOCOL_VERSION, "this line is the old shape");

        let Request::CreateSession(create) = envelope.request else {
            panic!("wrong variant");
        };
        assert_eq!(create.project_path, None);
        assert_eq!(create.parent_session_id, None);
        assert_eq!(create.model, None);
        assert_eq!(create.effort, None);
        assert_eq!(create.harness, None);
        assert_eq!(create.base, None);
        assert_eq!(create.title, None);
    }

    /// A v9 CLI still names the base `from`, and an app that read it as
    /// nothing would start that session at `origin/<default>` unremarked.
    #[test]
    fn from_still_reads_as_base() {
        let envelope: Envelope =
            serde_json::from_str(r#"{"v":6,"cmd":"create_session","prompt":"hi","from":"main"}"#).unwrap();
        let Request::CreateSession(create) = envelope.request else { panic!("wrong variant") };
        assert_eq!(create.base.as_deref(), Some("main"));
    }

    /// Everything an app 0.26.0 (v6) could parse goes out as v6, so a stable
    /// app answers it; drafts go out as v7 and are refused there by version.
    /// And the constant is the newest any request needs — a bump that raises
    /// it and stamps nothing with it would ship a version nobody sends.
    #[test]
    fn each_request_stamps_the_oldest_version_that_carries_it() {
        let browser = BrowserRequest {
            session_id: "s".into(),
            action: BrowserAction::Back,
        };
        let old = [
            Request::CreateSession(Default::default()),
            Request::ListSessions(Default::default()),
            Request::SendMessage(Default::default()),
            Request::LinkIssues(Default::default()),
            Request::Browser(browser),
        ];
        let drafts = [
            Request::CreateDraft(Default::default()),
            Request::ListDrafts(Default::default()),
            Request::RemoveDraft(Default::default()),
            Request::StartDraft(Default::default()),
        ];

        for request in &old {
            assert_eq!(Envelope::new(request.clone()).v, 6, "{request:?}");
        }
        for request in &drafts {
            assert_eq!(Envelope::new(request.clone()).v, 7, "{request:?}");
        }
        let share = Request::Share(ShareRequest { session_id: "s".into(), action: ShareAction::List });
        assert_eq!(Envelope::new(share.clone()).v, 8);
        let servers = [
            Request::AddServer(Default::default()),
            Request::ListServers,
            Request::RemoveServer(Default::default()),
            Request::RenameServer(Default::default()),
            Request::SetServerOn(Default::default()),
        ];
        for request in &servers {
            assert_eq!(Envelope::new(request.clone()).v, 9, "{request:?}");
        }
        let stanced = [
            Request::CreateSession(CreateSession { permission_mode: Some("plan".into()), ..Default::default() }),
            Request::CreateDraft(CreateDraft { permission_mode: Some("plan".into()), ..Default::default() }),
        ];
        for request in &stanced {
            assert_eq!(Envelope::new(request.clone()).v, 29, "{request:?}");
        }
        // Only a switch naming its way: without one it is v11's and an older
        // app keeps the way already picked, which is what was asked.
        let tailnet = Request::SetRemoteAccess(SetRemoteAccess { on: true, tailscale: Some(true) });
        assert_eq!(Envelope::new(tailnet.clone()).v, 33);
        let github = Request::GithubToken;
        assert_eq!(Envelope::new(github.clone()).v, 34);
        let based = [
            Request::CreateSession(CreateSession { base: Some("main".into()), ..Default::default() }),
            Request::CreateDraft(CreateDraft { base: Some("main".into()), ..Default::default() }),
        ];
        let sessions = [
            Request::RenameSession(Default::default()),
            Request::StopSession(Default::default()),
            Request::SettleSession(Default::default()),
            Request::SetAside(Default::default()),
            Request::ListShares(Default::default()),
        ];
        for request in based.iter().chain(&sessions) {
            assert_eq!(Envelope::new(request.clone()).v, 10, "{request:?}");
        }
        let remote = Request::SetRemoteAccess(Default::default());
        assert_eq!(Envelope::new(remote.clone()).v, 11);
        let elsewhere = Request::OnMachine(OnMachine {
            machine: "vps".into(),
            request: Box::new(Request::ListSessions(Default::default())),
        });
        assert_eq!(Envelope::new(elsewhere.clone()).v, 12);
        let forwarded = Request::OnMachine(OnMachine {
            machine: "vps".into(),
            request: Box::new(Request::Sandbox(SandboxCall { verb: SandboxRequest::Status, account: Some("boat".into()) })),
        });
        assert_eq!(Envelope::new(forwarded).v, 44, "a forwarded request carries its own version");
        let video = Request::AddVideo(AddVideo { session_id: "s".into(), path: "/v.mov".into(), name: None });
        assert_eq!(Envelope::new(video.clone()).v, 13);
        let sharing = Request::ShareMachines(Default::default());
        assert_eq!(Envelope::new(sharing.clone()).v, 14);
        let assistants = [
            Request::PairAssistant(Default::default()),
            Request::ListAssistants,
            Request::RevokeAssistant(Default::default()),
        ];
        for request in &assistants {
            assert_eq!(Envelope::new(request.clone()).v, 15, "{request:?}");
        }
        let link = [Request::Login, Request::LinkStatus, Request::Logout];
        for request in &link {
            assert_eq!(Envelope::new(request.clone()).v, 16, "{request:?}");
        }
        let bots = [
            Request::CreateBot(Default::default()),
            Request::ListBots,
            Request::RenameBot(Default::default()),
            Request::RemoveBot(Default::default()),
            Request::SendToBot(Default::default()),
        ];
        for request in &bots {
            assert_eq!(Envelope::new(request.clone()).v, 17, "{request:?}");
        }
        let card = Request::MergeCard(Default::default());
        assert_eq!(Envelope::new(card.clone()).v, 18);
        let need = Request::SetNeed(Default::default());
        assert_eq!(Envelope::new(need.clone()).v, 19);
        let react = Request::React(Default::default());
        assert_eq!(Envelope::new(react.clone()).v, 20);
        let image = Request::AddImage(AddVideo { session_id: "s".into(), path: "/a.png".into(), name: None });
        assert_eq!(Envelope::new(image.clone()).v, 21);
        let model = Request::SetModel(Default::default());
        assert_eq!(Envelope::new(model.clone()).v, 22);
        let routines = [
            Request::AddRoutine(Default::default()),
            Request::ListRoutines(Default::default()),
            Request::SetRoutinePaused(Default::default()),
            Request::RemoveRoutine(Default::default()),
            Request::RunRoutine(Default::default()),
        ];
        for request in &routines {
            assert_eq!(Envelope::new(request.clone()).v, 23, "{request:?}");
        }
        // Only a pick needs the server that keeps it.
        let picked = Request::CreateBot(CreateBot { effort: Some("low".into()), ..Default::default() });
        assert_eq!(Envelope::new(picked.clone()).v, 50);
        // Only an ask needs the app that passes the answer back.
        let ask = Request::SendToBot(SendToBot { ask: true, ..Default::default() });
        assert_eq!(Envelope::new(ask.clone()).v, 24);
        let detach = Request::DetachSession(Default::default());
        assert_eq!(Envelope::new(detach.clone()).v, 25);
        let attach = Request::AttachSession(Default::default());
        assert_eq!(Envelope::new(attach.clone()).v, 26);
        let issues = Request::IssueCard(Default::default());
        assert_eq!(Envelope::new(issues.clone()).v, 27);
        let secrets = [Request::SecretPath(Default::default()), Request::ListSecrets];
        for request in &secrets {
            assert_eq!(Envelope::new(request.clone()).v, 28, "{request:?}");
        }
        let cancel = Request::CancelSecret(Default::default());
        assert_eq!(Envelope::new(cancel.clone()).v, 30);
        // Every ask needs the server that answers with grants, never paths.
        let several = Request::RequestSecret(RequestSecret { more: vec!["B".into()], ..Default::default() });
        assert_eq!(Envelope::new(several.clone()).v, 49);
        let vaulted = [Request::RequestSecret(Default::default()), Request::GetSecret(Default::default())];
        for request in &vaulted {
            assert_eq!(Envelope::new(request.clone()).v, 49, "{request:?}");
        }
        let transcription = [
            Request::ListTranscription,
            Request::DownloadTranscription(Default::default()),
            Request::CancelTranscriptionDownload(Default::default()),
            Request::DeleteTranscription(Default::default()),
            Request::SelectTranscription(Default::default()),
        ];
        for request in &transcription {
            assert_eq!(Envelope::new(request.clone()).v, 31, "{request:?}");
        }
        let library =
            [Request::AddLibraryItem(Default::default()), Request::ListLibrary(Default::default()), Request::RemoveLibraryItem(Default::default())];
        for request in &library {
            assert_eq!(Envelope::new(request.clone()).v, 32, "{request:?}");
        }
        let sized = Request::CreateSession(CreateSession { size: Some("8cpu-16gb".into()), ..Default::default() });
        let repo_token = Request::GithubRepoToken(GithubRepoToken { repo: "acme/app".into() });
        assert_eq!(Envelope::new(repo_token.clone()).v, 37);
        assert_eq!(Envelope::new(sized.clone()).v, 36);
        let asked = [
            Request::AskQuestion(Default::default()),
            Request::CloseQuestion(Default::default()),
            Request::ListQuestions(Default::default()),
        ];
        let memory = Request::BotMemory(Default::default());
        assert_eq!(Envelope::new(memory.clone()).v, 39);
        let message = Request::ReadMessage(Default::default());
        assert_eq!(Envelope::new(message.clone()).v, 40);
        let sandbox = Request::Sandbox(SandboxRequest::Status.into());
        assert_eq!(Envelope::new(sandbox.clone()).v, 41);
        let terminal = Request::Terminal(TerminalRequest {
            session_id: "s".into(),
            action: TerminalAction::Read { lines: None },
            tab: None,
        });
        assert_eq!(Envelope::new(terminal.clone()).v, 42);
        let tabbed = Request::Terminal(TerminalRequest {
            session_id: "s".into(),
            action: TerminalAction::Press { key: "ctrl-c".into() },
            tab: Some("Terminal 2".into()),
        });
        assert_eq!(Envelope::new(tabbed.clone()).v, 45);
        let listed = Request::Terminal(TerminalRequest { session_id: "s".into(), action: TerminalAction::List, tab: None });
        assert_eq!(Envelope::new(listed.clone()).v, 45);
        let log = Request::Sandbox(SandboxRequest::Log { repo: "o/r".into(), app: None }.into());
        assert_eq!(Envelope::new(log.clone()).v, 43);
        let account = Request::Sandbox(SandboxCall { verb: SandboxRequest::Status, account: Some("boat".into()) });
        assert_eq!(Envelope::new(account.clone()).v, 44);
        let add = Request::Sandbox(SandboxRequest::Connect { provider: "boat".into(), key: "k".into(), add: true }.into());
        assert_eq!(Envelope::new(add.clone()).v, 44);
        let other = Request::Sandbox(SandboxRequest::Connect { provider: "instabox".into(), key: "k".into(), add: false }.into());
        assert_eq!(Envelope::new(other.clone()).v, 46);
        let gone = Request::Sandbox(SandboxRequest::Disconnect { provider: "e2b".into() }.into());
        assert_eq!(Envelope::new(gone.clone()).v, 46);
        let boat = Request::Sandbox(SandboxRequest::Disconnect { provider: "Boat".into() }.into());
        assert_eq!(Envelope::new(boat.clone()).v, 41);
        let plugin = Request::Plugin(PluginRequest::Add { source: "/x".into() });
        assert_eq!(Envelope::new(plugin.clone()).v, 47);
        let check = Request::Plugin(PluginRequest::Check { source: "/x".into(), fields: Default::default(), write_to: None });
        assert_eq!(Envelope::new(check.clone()).v, 51);
        let tracker = Request::Tracker(TrackerRequest::Trackers);
        assert_eq!(encode_line(&Envelope::new(tracker.clone())).unwrap().trim(), r#"{"v":51,"cmd":"tracker","verb":"trackers"}"#);
        let keyed = Request::IssueCard(IssueCard { keys: vec!["WEB-12".into()], ..Default::default() });
        assert_eq!(Envelope::new(keyed.clone()).v, 51);
        // A sign-in ask is still a secret ask, so it rides v49 with the rest.
        let sign_in = Request::RequestSecret(RequestSecret { sign_in: Some(Default::default()), ..Default::default() });
        assert_eq!(Envelope::new(sign_in.clone()).v, 49);
        let newest = old
            .iter()
            .chain(&drafts)
            .chain([&share])
            .chain(&servers)
            .chain(&sessions)
            .chain([&remote, &elsewhere, &video, &sharing])
            .chain(&assistants)
            .chain(&link)
            .chain(&bots)
            .chain([&card, &need, &react, &image, &model])
            .chain(&routines)
            .chain([&ask, &detach, &attach, &issues])
            .chain(&secrets)
            .chain(&stanced)
            .chain([&cancel])
            .chain(&transcription)
            .chain(&library)
            .chain([&tailnet, &github, &several, &sized, &repo_token])
            .chain(&asked)
            .chain([&memory, &message, &sandbox, &terminal, &log, &account, &add, &tabbed, &listed, &other, &gone, &plugin, &check, &tracker, &keyed, &sign_in, &picked])
            .chain(&vaulted)
            .map(Request::version)
            .max();
        assert_eq!(newest, Some(PROTOCOL_VERSION));
        assert!(OLDEST_SPOKEN <= PROTOCOL_VERSION);
    }

    /// A verb inside the `cmd`-tagged request rides beside it, unit or not.
    #[test]
    fn sandbox_verbs_round_trip() {
        let line = encode_line(&Envelope::new(Request::Sandbox(SandboxRequest::Status.into()))).unwrap();
        assert_eq!(line.trim(), r#"{"v":41,"cmd":"sandbox","verb":"status"}"#);
        let set = Request::Sandbox(SandboxCall {
            verb: SandboxRequest::Set {
                repo: "o/r".into(),
                change: SandboxSetupChange { install: Some("make".into()), ..Default::default() },
            },
            account: Some("Dray 2".into()),
        });
        let back: Envelope = serde_json::from_str(&encode_line(&Envelope::new(set)).unwrap()).unwrap();
        let Request::Sandbox(SandboxCall { verb: SandboxRequest::Set { repo, change }, account }) = back.request else {
            panic!("{back:?}")
        };
        assert_eq!((repo.as_str(), change.install.as_deref(), account.as_deref()), ("o/r", Some("make"), Some("Dray 2")));
        // A v41 CLI's line, with no account, still reads, and so does a unit verb carrying one.
        let old: Envelope = serde_json::from_str(r#"{"v":41,"cmd":"sandbox","verb":"connect","provider":"boat","key":"k"}"#).unwrap();
        let Request::Sandbox(SandboxCall { verb: SandboxRequest::Connect { add: false, .. }, account: None }) = old.request else {
            panic!("{old:?}")
        };
        let unit: Envelope = serde_json::from_str(r#"{"v":44,"cmd":"sandbox","verb":"sign_in_cancel","account":"boat"}"#).unwrap();
        let Request::Sandbox(SandboxCall { verb: SandboxRequest::SignInCancel, account: Some(_) }) = unit.request else {
            panic!("{unit:?}")
        };
    }

    /// A unit variant inside a flattened, internally tagged enum: the one shape
    /// no other request exercises.
    #[test]
    fn list_servers_round_trips() {
        let line = encode_line(&Envelope::new(Request::ListServers)).unwrap();
        assert_eq!(line.trim(), r#"{"v":9,"cmd":"list_servers"}"#);
        let back: Envelope = serde_json::from_str(&line).unwrap();
        assert!(matches!(back.request, Request::ListServers));
    }

    /// The wrapped request nests whole, its own tag and all.
    #[test]
    fn a_request_on_another_machine_round_trips() {
        let send = Request::SendMessage(SendMessage { session_id: "s".into(), prompt: "hi".into(), from_session_id: None });
        let line = encode_line(&Envelope::new(Request::OnMachine(OnMachine { machine: "vps".into(), request: Box::new(send) }))).unwrap();
        let back: Envelope = serde_json::from_str(&line).unwrap();
        let Request::OnMachine(on) = back.request else { panic!("wrong variant") };
        assert_eq!(on.machine, "vps");
        assert!(matches!(*on.request, Request::SendMessage(ref s) if s.prompt == "hi"));
    }

    /// A forward that says nothing about how its base was named forks it, so an
    /// older app's line reads as it always did, and only `true` goes on the wire.
    #[test]
    fn a_base_is_a_fork_unless_marked_a_branch() {
        let old: CreateSession = serde_json::from_str(r#"{"prompt":"p","base":"feature"}"#).unwrap();
        assert!(!old.base_as_branch);
        let line = serde_json::to_string(&old).unwrap();
        assert!(!line.contains("base_as_branch"), "{line}");
        let named = CreateDraft { base: Some("feature".into()), base_as_branch: true, ..Default::default() };
        let back: CreateDraft = serde_json::from_str(&serde_json::to_string(&named).unwrap()).unwrap();
        assert!(back.base_as_branch);
    }

    /// One home is one pipe however its path is spelled, and two homes never
    /// share one.
    #[test]
    fn a_socket_path_names_one_pipe() {
        let name = pipe_name(r"C:\Users\me\.dray\dray.sock");
        assert!(name.starts_with(r"\\.\pipe\dray-"), "{name}");
        assert_eq!(name, pipe_name("c:/users/ME/.dray/dray.sock"));
        assert_ne!(name, pipe_name(r"C:\Users\me\.dray-dev\dray.sock"));
        assert_eq!(pipe_name(&name), name);
    }

    #[test]
    fn endpoint_prefers_the_environment() {
        // Serialized against the other env-reading test by running in one
        // process; `set_var` is process-wide.
        std::env::set_var("DRAY_ENDPOINT", "/tmp/custom.sock");
        assert_eq!(endpoint().as_deref(), Some("/tmp/custom.sock"));

        // Empty reads as unset rather than as an address, so an exported-but-
        // blank var falls back instead of failing to connect to "".
        std::env::set_var("DRAY_ENDPOINT", "");
        assert!(endpoint().unwrap().ends_with("dray.sock"));

        // The socket follows the data directory, and an endpoint named
        // outright still wins over it. Joined rather than spelled out: a
        // Windows path uses a backslash here.
        std::env::set_var("DRAY_HOME", "/tmp/other-home");
        let expected = PathBuf::from("/tmp/other-home").join(SOCKET_NAME);
        assert_eq!(endpoint().as_deref(), Some(expected.to_string_lossy().as_ref()));
        std::env::set_var("DRAY_ENDPOINT", "/tmp/custom.sock");
        assert_eq!(endpoint().as_deref(), Some("/tmp/custom.sock"));

        std::env::set_var("DRAY_HOME", "");
        std::env::remove_var("DRAY_ENDPOINT");
        let tail = PathBuf::from(".dray").join(SOCKET_NAME);
        assert!(endpoint().unwrap().ends_with(tail.to_string_lossy().as_ref()));

        std::env::remove_var("DRAY_HOME");
    }
}
