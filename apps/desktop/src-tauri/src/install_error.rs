//! Why an install failed: which step, and what kind of error, each from a
//! fixed list. The reader gets a sentence; analytics gets the two names and
//! nothing else, never the sentence, a path or the installer's output.
//!
//! The kind is read off what does not change with Windows' language: an exit
//! code, an `HRESULT`, a .NET status, an exception's name. An installer's own
//! words are searched last, and then only for the report: the reader is shown
//! those words themselves, not a guess at what they mean.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

use crate::analytics::OnboardingStep;
use crate::harness::Harness;
use crate::tool_install::{CANCELLED, NO_INSTALLER, NO_PRIVILEGE};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStep {
    /// Looking for a way to install it here.
    Prepare,
    /// Node.js, which pi needs first.
    Node,
    /// curl, which some installers need first on Linux.
    Curl,
    /// Fetching the vendor's install script.
    FetchScript,
    /// Running it, its own downloads included.
    RunScript,
    /// winget, scoop, Homebrew, apt and the like.
    PackageManager,
    /// Asking which installer is the newest.
    FindInstaller,
    DownloadInstaller,
    RunInstaller,
    /// It installed, and Dray looked for it.
    FindTool,
    /// gh's sign-in, up to the code it shows.
    RequestCode,
    /// The same sign-in, waiting for that code to be entered.
    WaitForCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The name did not resolve, or nothing answered.
    Offline,
    /// The secure connection could not be made.
    Tls,
    /// The server answered with an error, or with a web page.
    Refused,
    ConnectionLost,
    TimedOut,
    /// Nothing moved for minutes, and it was stopped.
    Stalled,
    Checksum,
    DiskFull,
    AccessDenied,
    /// It needs an administrator, or a password nothing here can ask for.
    NeedsAdmin,
    Cancelled,
    FileInUse,
    Antivirus,
    /// Smart App Control, AppLocker or a Group Policy, on scripts or on
    /// Windows Installer.
    BlockedByPolicy,
    MissingCommand,
    /// winget's own list of packages is missing or broken.
    PackageList,
    Unsupported,
    NoInstaller,
    NotFound,
    /// A sign-in's code lapsed before it was entered.
    CodeExpired,
    /// The reader turned the sign-in down on GitHub's page.
    Denied,
    /// This machine's clock runs fast enough for GitHub to refuse gh's asking.
    ClockSkew,
    /// The program could not be run at all.
    NotStarted,
    Unknown,
}

impl ErrorKind {
    /// One a second try can clear.
    pub fn is_network(self) -> bool {
        matches!(self, Self::Offline | Self::Tls | Self::ConnectionLost | Self::TimedOut)
    }

    /// What to tell the reader, or `None` where only the installer's own words
    /// say anything.
    fn sentence(self) -> Option<&'static str> {
        Some(match self {
            Self::Offline => "couldn't reach the download server. Check your connection, VPN or firewall",
            Self::Tls => "couldn't make a secure connection to the download server",
            Self::Refused => "the download server refused the request. It may not serve your network or region",
            Self::ConnectionLost => "the connection dropped during the download",
            Self::TimedOut => "the download server took too long to answer",
            Self::Stalled => "the download stopped partway. Check your connection and try again",
            Self::Checksum => "the download arrived damaged",
            Self::DiskFull => "the disk is full",
            Self::AccessDenied => "access to a file or folder was denied",
            Self::NeedsAdmin => "it needs an administrator",
            Self::FileInUse => "a file it needs is in use",
            Self::Antivirus => "antivirus software blocked the installer",
            Self::BlockedByPolicy => "Windows is set to block this install on this PC",
            Self::PackageList => "winget couldn't read its package list",
            Self::Cancelled
            | Self::MissingCommand
            | Self::Unsupported
            | Self::NoInstaller
            | Self::NotFound
            | Self::CodeExpired
            | Self::Denied
            | Self::ClockSkew
            | Self::NotStarted
            | Self::Unknown => return None,
        })
    }

    /// Off an `HRESULT`, a Win32 error, or an exit code that is either.
    pub fn from_code(code: i32) -> Self {
        let code = code as u32;
        // FACILITY_WIN32: the plain error is the low half.
        let win32 = if code >> 16 == 0x8007 { code & 0xffff } else { code };
        match win32 {
            5 | 65 => Self::AccessDenied,
            32 | 33 => Self::FileInUse,
            39 | 112 => Self::DiskFull,
            225 | 226 => Self::Antivirus,
            740 | 1925 => Self::NeedsAdmin,
            1223 | 1602 => Self::Cancelled,
            // Group Policy, AppLocker, and the installer service's own.
            1260 | 1625 | 4551 => Self::BlockedByPolicy,
            1618 => Self::FileInUse,
            1633 => Self::Unsupported,
            12002 => Self::TimedOut,
            12007 | 12029 => Self::Offline,
            12030 | 12031 => Self::ConnectionLost,
            12038 | 12044 | 12045 | 12157 | 12175 => Self::Tls,
            _ => match code {
                0x8A15_0008 | 0x8A15_002E | 0x8A15_0040 => Self::ConnectionLost,
                0x8A15_000A | 0x8A15_000B | 0x8A15_000F | 0x8A15_0014 | 0x8A15_0015 | 0x8A15_003F | 0x8A15_0045
                | 0x8A15_004B => Self::PackageList,
                0x8A15_0010 => Self::Unsupported,
                0x8A15_0011 => Self::Checksum,
                0x8A15_0019 => Self::NeedsAdmin,
                0x8A15_001B | 0x8A15_001C | 0x8A15_003A | 0x8A15_010F => Self::BlockedByPolicy,
                0x8A15_005E => Self::Tls,
                0x8A15_0101..=0x8A15_0103 => Self::FileInUse,
                0x8A15_0105 => Self::DiskFull,
                0x8A15_0107 => Self::Offline,
                0x8A15_010C => Self::Cancelled,
                _ => Self::Unknown,
            },
        }
    }

    /// Off a program's exit code. Small ones are each program's own.
    pub fn from_exit(code: i32) -> Self {
        if (0..1000).contains(&code) {
            Self::Unknown
        } else {
            Self::from_code(code)
        }
    }

    /// Off an installer's own words, in English, for the report alone.
    pub fn from_words(text: &str) -> Self {
        let text = text.to_lowercase();
        let says = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
        if says(&["malicious content", "contains a virus", "potentially unwanted software"]) {
            Self::Antivirus
        } else if says(&["blocked by group policy", "language mode", "running scripts is disabled", "application control"]) {
            Self::BlockedByPolicy
        } else if says(&["not enough space", "no space left", "disk is full", "enospc"]) {
            Self::DiskFull
        } else if says(&["ssl/tls", "certificate", "secure channel"]) {
            Self::Tls
        } else if says(&["could not resolve", "couldn't resolve", "could not be resolved", "enotfound", "econnrefused", "unable to connect", "failed to connect", "network is unreachable", "temporary failure in name resolution"]) {
            Self::Offline
        } else if says(&["timed out", "timeout"]) {
            Self::TimedOut
        } else if says(&["connection was closed", "connection reset", "econnreset", "interrupted"]) {
            Self::ConnectionLost
        } else if says(&["checksum", "hash mismatch", "sha256 mismatch"]) {
            Self::Checksum
        } else if says(&["access is denied", "access to the path", "permission denied", "eacces", "eperm"]) {
            Self::AccessDenied
        } else if says(&["being used by another process", "ebusy", "could not get lock"]) {
            Self::FileInUse
        } else if says(&["(403)", "(404)", "(429)", "error: 403", "error: 404", "rate limit", "status code"]) {
            Self::Refused
        } else if says(&["command not found", "is not recognized as"]) {
            Self::MissingCommand
        } else {
            Self::Unknown
        }
    }

    /// npm's own code for what stopped it, off its `npm error code ENOSPC`.
    pub fn from_npm(text: &str) -> Self {
        let code = text.lines().rev().find_map(|line| {
            let (_, code) = line.split_once("npm error code ").or_else(|| line.split_once("npm ERR! code "))?;
            Some(code.trim())
        });
        match code {
            Some("ENOTFOUND" | "ECONNREFUSED" | "EAI_AGAIN" | "ENETUNREACH" | "EHOSTUNREACH") => Self::Offline,
            Some("ETIMEDOUT" | "ERR_SOCKET_TIMEOUT") => Self::TimedOut,
            Some("ECONNRESET" | "EPIPE") => Self::ConnectionLost,
            Some("CERT_HAS_EXPIRED" | "SELF_SIGNED_CERT_IN_CHAIN" | "UNABLE_TO_GET_ISSUER_CERT_LOCALLY" | "UNABLE_TO_VERIFY_LEAF_SIGNATURE") => Self::Tls,
            Some("E401" | "E403" | "E404" | "E429") => Self::Refused,
            Some("EINTEGRITY") => Self::Checksum,
            Some("ENOSPC") => Self::DiskFull,
            Some("EACCES" | "EPERM") => Self::AccessDenied,
            Some("EBUSY") => Self::FileInUse,
            _ => Self::Unknown,
        }
    }

    pub fn from_io(err: &std::io::Error) -> Self {
        use std::io::ErrorKind as Io;
        match err.kind() {
            Io::StorageFull => Self::DiskFull,
            Io::PermissionDenied => Self::AccessDenied,
            Io::NotFound => Self::MissingCommand,
            _ if cfg!(windows) => err.raw_os_error().map_or(Self::Unknown, Self::from_code),
            _ => Self::Unknown,
        }
    }

    /// Off a request or a verified download, by the errors under it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn from_download(err: &(dyn std::error::Error + 'static)) -> Self {
        let mut at = Some(err);
        let (mut found, mut words) = (Self::Unknown, String::new());
        while let Some(err) = at {
            words = format!("{words} {err}");
            if err.is::<crate::download::Stalled>() {
                return Self::Stalled;
            }
            if let Some(err) = err.downcast_ref::<crate::download::Mismatch>() {
                return if err.short { Self::ConnectionLost } else { Self::Checksum };
            }
            if let Some(err) = err.downcast_ref::<reqwest::Error>() {
                found = if err.is_status() {
                    Self::Refused
                } else if err.is_timeout() {
                    Self::TimedOut
                } else if err.is_connect() {
                    Self::Offline
                } else {
                    Self::ConnectionLost
                };
            } else if let Some(err) = err.downcast_ref::<std::io::Error>() {
                let kind = Self::from_io(err);
                if matches!(kind, Self::DiskFull | Self::AccessDenied | Self::FileInUse | Self::Antivirus) && found == Self::Unknown {
                    return kind;
                }
            }
            at = err.source();
        }
        // reqwest calls a refused certificate a failed connection.
        match found {
            Self::Offline | Self::ConnectionLost if Self::from_words(&words) == Self::Tls => Self::Tls,
            _ => found,
        }
    }
}

/// An install that failed. `Display` is what the reader sees.
#[derive(Debug, Clone, PartialEq)]
pub struct InstallError {
    pub step: InstallStep,
    pub kind: ErrorKind,
    said: String,
}

impl InstallError {
    /// `kind` known for certain, so said plainly after "`what` install failed".
    pub fn known(step: InstallStep, kind: ErrorKind, what: &str) -> Self {
        let said = match (kind, kind.sentence()) {
            (ErrorKind::Cancelled, _) => CANCELLED.into(),
            (_, Some(sentence)) => format!("{what} install failed: {sentence}"),
            (_, None) => format!("{what} install failed"),
        };
        Self { step, kind, said }
    }

    /// In the words given: a sentinel, Dray's own, or the installer's.
    pub fn saying(step: InstallStep, kind: ErrorKind, said: impl Into<String>) -> Self {
        Self { step, kind, said: said.into() }
    }

    pub fn no_installer() -> Self {
        Self::saying(InstallStep::Prepare, ErrorKind::NoInstaller, NO_INSTALLER)
    }

    #[cfg(target_os = "linux")]
    pub fn no_privilege() -> Self {
        Self::saying(InstallStep::Prepare, ErrorKind::NeedsAdmin, NO_PRIVILEGE)
    }

    /// The one of two failed routes worth telling: the later, which got past
    /// what stopped the first, unless it says less. winget's broken package
    /// list says less than why a tool's own installer failed.
    pub fn or(self, then: Self) -> Self {
        let says = |err: &Self| match err.kind {
            ErrorKind::NoInstaller => 0,
            ErrorKind::Unknown => 1,
            ErrorKind::PackageList => 2,
            _ => 3,
        };
        if says(&then) >= says(&self) {
            then
        } else {
            self
        }
    }

    /// The same failure as a step of installing `harness`, which needs `tool`.
    /// A sentinel passes through, so onboarding can act on it.
    pub fn needed_by(self, harness: Harness, tool: &str, step: InstallStep) -> Self {
        let said = match self.said.as_str() {
            CANCELLED | NO_INSTALLER | NO_PRIVILEGE => self.said,
            said => format!("{} needs {tool}, and installing it failed: {}", harness.label(), without_lead(said, tool)),
        };
        Self { step, said, ..self }
    }
}

/// `said` without its own "`tool` install failed: ", already said around it.
fn without_lead<'a>(said: &'a str, tool: &str) -> &'a str {
    said.strip_prefix(tool).and_then(|s| s.strip_prefix(" install failed: ")).unwrap_or(said)
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

type Failures = HashMap<(OnboardingStep, Option<Harness>), (InstallStep, ErrorKind)>;

/// Each install's latest failure. The webview reports a failed step and holds
/// only its sentence, so the server that ran the install adds these two.
static LATEST: Mutex<Option<Failures>> = Mutex::new(None);

/// Keeps how an install ended, and hands its result on as the wire has it.
pub fn remember<T>(step: OnboardingStep, harness: Option<Harness>, result: Result<T, InstallError>) -> Result<T, String> {
    let mut latest = LATEST.lock().unwrap();
    let latest = latest.get_or_insert_default();
    match &result {
        Ok(_) => latest.remove(&(step, harness)),
        Err(err) => latest.insert((step, harness), (err.step, err.kind)),
    };
    result.map_err(|err| err.to_string())
}

/// Keeps where `step` stands, for a step that is no install.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub fn note(step: OnboardingStep, harness: Option<Harness>, at: InstallStep, kind: ErrorKind) {
    LATEST.lock().unwrap().get_or_insert_default().insert((step, harness), (at, kind));
}

#[cfg(any(feature = "serve", feature = "desktop"))]
pub fn clear(step: OnboardingStep, harness: Option<Harness>) {
    LATEST.lock().unwrap().get_or_insert_default().remove(&(step, harness));
}

pub fn latest(step: OnboardingStep, harness: Option<Harness>) -> Option<(InstallStep, ErrorKind)> {
    LATEST.lock().unwrap().as_ref()?.get(&(step, harness)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_reads_as_its_kind_in_either_spelling() {
        let kind = |code: u32| ErrorKind::from_code(code as i32);
        assert_eq!(kind(0x8007_0070), ErrorKind::DiskFull);
        assert_eq!(kind(112), ErrorKind::DiskFull);
        assert_eq!(kind(0x8007_0005), ErrorKind::AccessDenied);
        assert_eq!(kind(0x8007_2ee7), ErrorKind::Offline);
        assert_eq!(kind(0x8A15_000F), ErrorKind::PackageList);
        assert_eq!(kind(0x8A15_005E), ErrorKind::Tls);
        assert_eq!(kind(0x8A15_010C), ErrorKind::Cancelled);
        assert_eq!(kind(1223), ErrorKind::Cancelled);
        assert_eq!(kind(0x8A15_0006), ErrorKind::Unknown);
    }

    /// An `exit 5` is the script's own number, never Windows' "access denied".
    #[test]
    fn a_small_exit_code_says_nothing() {
        assert_eq!(ErrorKind::from_exit(5), ErrorKind::Unknown);
        assert_eq!(ErrorKind::from_exit(1602), ErrorKind::Cancelled);
        assert_eq!(ErrorKind::from_exit(0x8007_0005_u32 as i32), ErrorKind::AccessDenied);
    }

    #[test]
    fn npm_names_what_stopped_it() {
        let text = "npm error code ECONNREFUSED\r\nnpm error syscall connect\r\nnpm error A complete log of this run can be found in: C:\\x\r\n";
        assert_eq!(ErrorKind::from_npm(text), ErrorKind::Offline);
        assert_eq!(ErrorKind::from_npm("npm ERR! code ENOSPC"), ErrorKind::DiskFull);
        assert_eq!(ErrorKind::from_npm("npm error code 1"), ErrorKind::Unknown);
    }

    /// The route that says why wins over one that had nothing to run or
    /// nothing to say.
    #[test]
    fn the_route_that_says_why_is_told() {
        let offline = || InstallError::known(InstallStep::FindInstaller, ErrorKind::Offline, "Git");
        let vague = || InstallError::saying(InstallStep::PackageManager, ErrorKind::Unknown, "failed");
        assert_eq!(InstallError::no_installer().or(offline()), offline());
        assert_eq!(offline().or(InstallError::no_installer()), offline());
        assert_eq!(vague().or(offline()), offline());
        assert_eq!(vague().or(InstallError::no_installer()), vague());
        let known = |kind| InstallError::known(InstallStep::RunInstaller, kind, "Git");
        for past in [ErrorKind::BlockedByPolicy, ErrorKind::Cancelled] {
            assert_eq!(known(past).or(known(ErrorKind::DiskFull)), known(ErrorKind::DiskFull));
        }
        assert_eq!(offline().or(known(ErrorKind::PackageList)), offline());
    }

    /// What an agent needed first is named once, and a sentinel onboarding
    /// acts on stays whole.
    #[test]
    fn a_failed_need_names_the_agent_and_the_tool() {
        let full = InstallError::known(InstallStep::DownloadInstaller, ErrorKind::DiskFull, "Node.js");
        let told = full.needed_by(Harness::Pi, "Node.js", InstallStep::Node);
        assert_eq!(told.to_string(), "pi needs Node.js, and installing it failed: the disk is full");
        assert_eq!((told.step, told.kind), (InstallStep::Node, ErrorKind::DiskFull));
        let asked = InstallError::known(InstallStep::RunInstaller, ErrorKind::Cancelled, "Node.js");
        assert_eq!(asked.needed_by(Harness::Pi, "Node.js", InstallStep::Node).to_string(), CANCELLED);
    }

    /// The report keeps an install's latest failure, and a retry that worked
    /// clears it.
    #[test]
    fn the_latest_failure_is_kept_until_it_installs() {
        let (step, harness) = (OnboardingStep::AgentInstall, Some(Harness::Other("a-test")));
        let failed: Result<(), _> = Err(InstallError::known(InstallStep::RunScript, ErrorKind::DiskFull, "x"));
        assert_eq!(remember(step, harness, failed), Err("x install failed: the disk is full".into()));
        assert_eq!(latest(step, harness), Some((InstallStep::RunScript, ErrorKind::DiskFull)));
        assert_eq!(remember(step, harness, Ok(())), Ok(()));
        assert_eq!(latest(step, harness), None);
    }

    /// A download is named by what broke under it: a port nothing listens on,
    /// a page that is not there, a file cut short, and the wrong bytes.
    #[tokio::test]
    async fn a_download_is_named_by_what_broke() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut asked = vec![0u8; 2048];
                let n = socket.read(&mut asked).await.unwrap_or(0);
                let answer: &[u8] = match String::from_utf8_lossy(&asked[..n]).split(' ').nth(1).unwrap_or("") {
                    "/missing" => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
                    "/cut" => b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nfour",
                    _ => b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nfour",
                };
                let _ = socket.write_all(answer).await;
            }
        });
        let part = std::env::temp_dir().join(format!("dray-named-{}", uuid::Uuid::new_v4()));
        let kind = async |url: String, size: u64| {
            let got = crate::download::download_verified(&url, &part, size, "0", || false, |_| {}).await;
            ErrorKind::from_download(got.unwrap_err().as_ref())
        };
        assert_eq!(kind(format!("http://127.0.0.1:{port}/missing"), 4).await, ErrorKind::Refused);
        assert_eq!(kind(format!("http://127.0.0.1:{port}/cut"), 10).await, ErrorKind::ConnectionLost);
        assert_eq!(kind(format!("http://127.0.0.1:{port}/four"), 4).await, ErrorKind::Checksum);
        assert_eq!(kind("http://127.0.0.1:9/".into(), 4).await, ErrorKind::Offline);
        let _ = std::fs::remove_file(&part);
    }
}
