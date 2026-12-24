//! Everything one command started, to stop it whole and nothing else.

#[cfg(unix)]
use std::collections::HashSet;
use std::time::Duration;
use tokio::process::{Child, Command};

/// How long an interrupted updater has to clean up after itself: npm takes
/// its half-done install back out, which was 9s here on a busy machine.
pub(crate) const CLEAN_UP: Duration = Duration::from_secs(30);
/// How long what was killed may take to be gone.
const GONE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(200);
#[cfg(unix)]
const LOOK: Duration = Duration::from_secs(5);

/// On Unix the command's process group and what left it: whatever is still
/// under the command, or carries the tag it was started with in its
/// environment. Once seen, one is known by its pid and start time, so that a
/// pid used again is never taken for it.
#[cfg(unix)]
pub(crate) struct Tree {
    group: u32,
    tag: String,
    left_group: HashSet<(u32, String)>,
}

#[cfg(unix)]
impl Tree {
    pub(crate) fn spawn(command: &mut Command) -> std::io::Result<(Child, Self)> {
        let tag = uuid::Uuid::new_v4().to_string();
        let child = command.process_group(0).env(TAG, &tag).spawn()?;
        let group = child.id().ok_or_else(|| std::io::Error::other("it ended at once"))?;
        Ok((child, Self { group, tag, left_group: HashSet::new() }))
    }

    /// Notes what runs of it now. Asked every few seconds while it works: a Mac
    /// hides the environment of its own programs, so of those one that leaves
    /// the group and outlives its parent can't be found afterwards.
    pub(crate) async fn look(&mut self) {
        self.live(false).await;
    }

    async fn live(&mut self, tagged: bool) -> Live {
        // Each `ps` has its own word for "with the environment".
        let every = match (tagged, cfg!(target_os = "macos")) {
            (false, _) => "-axww",
            (true, true) => "-axwwE",
            (true, false) => "axeww",
        };
        let mut ps = Command::new("ps");
        ps.args([every, "-o", "pid=,ppid=,pgid=,stat=,lstart=,command="]).env("LC_ALL", "C").kill_on_drop(true);
        match tokio::time::timeout(LOOK, ps.output()).await {
            Ok(Ok(out)) if out.status.success() => self.found_in(&String::from_utf8_lossy(&out.stdout)),
            // No `ps`, as in a slim container: the group can still be asked for.
            // SAFETY: signal 0 only asks whether it is there.
            _ => Live { group: unsafe { libc::kill(-(self.group as libc::pid_t), 0) } == 0, others: Vec::new(), listed: false },
        }
    }

    fn found_in(&mut self, table: &str) -> Live {
        let tag = format!("{TAG}={}", self.tag);
        let rows: Vec<Row> = table.lines().filter_map(|line| Row::read(line, &tag)).collect();
        let mut ours: HashSet<u32> = rows
            .iter()
            .filter(|row| row.tagged || row.group == self.group || self.left_group.contains(&(row.pid, row.born.clone())))
            .map(|row| row.pid)
            .collect();
        loop {
            let more: Vec<u32> =
                rows.iter().filter(|row| ours.contains(&row.parent) && !ours.contains(&row.pid)).map(|row| row.pid).collect();
            if more.is_empty() {
                break;
            }
            ours.extend(more);
        }
        let mut live = Live { group: false, others: Vec::new(), listed: true };
        for row in rows.into_iter().filter(|row| row.runs && ours.contains(&row.pid)) {
            if row.group == self.group {
                live.group = true;
            } else {
                live.others.push(row.pid);
                self.left_group.insert((row.pid, row.born));
            }
        }
        live
    }

    /// Interrupts all of it, as Ctrl-C would, gives it `clean_up` to end on
    /// its own, then kills what is left. Whether all of it stopped.
    ///
    /// One interrupt alone: npm takes a second for "leave it half done".
    pub(crate) async fn stop(mut self, child: &mut Child, clean_up: Duration) -> bool {
        let mut live = self.live(true).await;
        self.signal(&live, libc::SIGINT);
        let kill_at = tokio::time::Instant::now() + clean_up;
        let give_up_at = kill_at + GONE;
        while live.group || !live.others.is_empty() {
            let now = tokio::time::Instant::now();
            if now >= give_up_at {
                return false;
            }
            if now >= kill_at {
                // Again each round, for one started just before its parent went.
                self.signal(&live, libc::SIGKILL);
            }
            tokio::time::sleep(POLL).await;
            // Otherwise not reaped until the end, so that no other process can
            // be given its pid, which names the group.
            if !live.listed {
                let _ = child.try_wait();
            }
            live = self.live(true).await;
        }
        child.wait().await.is_ok()
    }

    fn signal(&self, live: &Live, signal: i32) {
        let group = live.group.then_some(-(self.group as libc::pid_t));
        for to in group.into_iter().chain(live.others.iter().map(|pid| *pid as libc::pid_t)) {
            // SAFETY: a plain signal to what was just listed.
            unsafe { libc::kill(to, signal) };
        }
    }
}

/// Set on the command, and so on all it starts.
#[cfg(unix)]
const TAG: &str = "DRAY_UPDATE";

#[cfg(unix)]
struct Live {
    group: bool,
    /// Ours, but in a group of their own.
    others: Vec<u32>,
    /// `false` where nothing told an ended process from a running one.
    listed: bool,
}

#[cfg(unix)]
struct Row {
    pid: u32,
    parent: u32,
    group: u32,
    /// Not one that has exited and waits to be reaped.
    runs: bool,
    born: String,
    tagged: bool,
}

#[cfg(unix)]
impl Row {
    fn read(line: &str, tag: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        Some(Self {
            pid: words.next()?.parse().ok()?,
            parent: words.next()?.parse().ok()?,
            group: words.next()?.parse().ok()?,
            runs: !words.next()?.starts_with('Z'),
            born: words.by_ref().take(5).collect::<Vec<_>>().join(" "),
            tagged: words.any(|word| word == tag),
        })
    }
}

/// On Windows a job, which every process the command starts joins and none
/// other can.
#[cfg(windows)]
pub(crate) struct Tree(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: a job handle is usable from any thread, and only this owns it.
#[cfg(windows)]
unsafe impl Send for Tree {}
#[cfg(windows)]
unsafe impl Sync for Tree {}

#[cfg(windows)]
impl Tree {
    pub(crate) fn spawn(command: &mut Command) -> std::io::Result<(Child, Self)> {
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: the job is checked and closed on drop; the child's handle
        // is open as long as `child`.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let tree = Self(job);
            let child = command.spawn()?;
            // One that has already ended cannot join, and has nothing to stop.
            if let Some(process) = child.raw_handle() {
                AssignProcessToJobObject(tree.0, process as _);
            }
            Ok((child, tree))
        }
    }

    pub(crate) async fn look(&mut self) {}

    fn running(&self) -> bool {
        use windows_sys::Win32::System::JobObjects::{
            JobObjectBasicAccountingInformation, QueryInformationJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        };
        // SAFETY: the out struct is a local of the size passed.
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let size = std::mem::size_of_val(&info) as u32;
            let read = QueryInformationJobObject(
                self.0,
                JobObjectBasicAccountingInformation,
                std::ptr::from_mut(&mut info).cast(),
                size,
                std::ptr::null_mut(),
            );
            read == 0 || info.ActiveProcesses > 0
        }
    }

    /// Ends all of it. Windows has no way to ask a program with no window.
    pub(crate) async fn stop(self, child: &mut Child, _clean_up: Duration) -> bool {
        // One it started before it joined the job is under it all the same.
        if let Some(pid) = child.id() {
            let _ = tokio::task::spawn_blocking(move || crate::platform::kill_tree(pid)).await;
        }
        // SAFETY: a job this owns.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
        let _ = child.kill().await;
        let until = tokio::time::Instant::now() + GONE;
        while self.running() {
            if tokio::time::Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(POLL).await;
        }
        true
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: made in `of`, closed once. What is still in it runs on.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// As macOS and Linux `ps` both print it.
    #[test]
    fn only_what_the_command_started_is_found() {
        let born = "Thu Dec 24 09:00:00 2026";
        let table = format!(
            "    1     0     1 Ss   {born} /sbin/init\n  100     1   100 Z    {born} [npm]\n  101     1   100 S+   {born} node\n\
             \x20 102   101   102 Ss   {born} sh\n  103   102   102 R    {born} curl\n  200     1   200 S    {born} node\n\
             \x20 201     1   201 S    {born} vim\n  300     1   300 Ss   {born} node HOME=/root {TAG}=ours\n\
             \x20 301     1   301 Ss   {born} node HOME=/root {TAG}=another\n"
        );
        let earlier = [(200, born), (201, "Thu Dec 24 08:00:00 2026")];
        let mut tree =
            Tree { group: 100, tag: "ours".into(), left_group: earlier.map(|(pid, born)| (pid, born.to_string())).into() };
        let live = tree.found_in(&table);
        assert!(live.group);
        assert_eq!(live.others, [102, 103, 200, 300], "201 is another program on a pid used again");
        assert!(tree.left_group.contains(&(102, born.to_string())));
        assert!(!tree.found_in(&format!("  100     1   100 Z    {born} [npm]\n")).group, "one that has ended still counts");
    }
}
