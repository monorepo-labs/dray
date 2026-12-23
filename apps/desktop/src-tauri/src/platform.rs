//! What Unix and Windows spell differently: whether a pid lives, killing one,
//! owner-only modes, the host name and the effective user; and on Windows the
//! user `PATH` and replacing a running `.exe`.

use std::path::Path;

/// Whether `pid` names a live process. On Unix `EPERM` counts as alive: a
/// process owned by another user is still a process.
pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    imp::pid_alive(pid)
}

/// Whether a Linux machine has no GPU, so its webview draws every frame on the
/// CPU. WebKitGTK names no renderer to the page, so the page has to ask here.
#[cfg(feature = "desktop")]
#[tauri::command]
pub fn draws_in_software() -> bool {
    cfg!(target_os = "linux")
        && !std::fs::read_dir("/dev/dri").is_ok_and(|nodes| {
            nodes.flatten().any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
        })
}

/// Tells the page when other windows cover this one whole, which WebKitGTK never
/// counts as hidden the way a Mac's webview does. Said by X11 alone, and not
/// under a compositor.
#[cfg(all(feature = "desktop", target_os = "linux"))]
pub fn report_covered(window: &tauri::WebviewWindow) {
    use gtk::{gdk, prelude::*};
    use tauri::Emitter;
    let Ok(shell) = window.gtk_window() else { return };
    let page = window.clone();
    shell.add_events(gdk::EventMask::VISIBILITY_NOTIFY_MASK);
    shell.connect_local("visibility-notify-event", false, move |values| {
        let event = values.get(1)?.get::<gdk::Event>().ok()?;
        let event = event.downcast_ref::<gdk::EventVisibility>()?;
        let _ = page.emit("window_covered", event.state() == gdk::VisibilityState::FullyObscured);
        Some(false.to_value())
    });
}

/// Takes the flags a login `Run` command carries ([`dray_proto::login`]) off a
/// server's arguments and applies them: `--env` pairs into this process's
/// environment, `--log` as its stdout and stderr, appended to. Called before
/// any thread starts. Answers the arguments left.
pub fn apply_launch_args(args: Vec<String>) -> Vec<String> {
    let (env, log, rest) = dray_proto::login::take_launch_args(args);
    for (key, value) in env {
        std::env::set_var(key, value);
    }
    if let Some(log) = log {
        let opened = std::fs::OpenOptions::new().create(true).append(true).open(&log);
        match opened {
            Ok(file) => redirect_std(file),
            Err(e) => eprintln!("could not open the log {log}: {e}"),
        }
    }
    rest
}

/// This process's stdout and stderr to `file` from here on, for itself and
/// every child it lets inherit them.
fn redirect_std(file: std::fs::File) {
    #[cfg(unix)]
    {
        use std::os::fd::IntoRawFd;
        let fd = file.into_raw_fd();
        // SAFETY: plain descriptor duplication onto the two standard ones.
        unsafe {
            libc::dup2(fd, 1);
            libc::dup2(fd, 2);
        }
    }
    // Rust asks `GetStdHandle` on every write, so swapping the handles is
    // enough; `hidden_console` keeps what it finds here.
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
        let handle = file.into_raw_handle();
        // SAFETY: a handle this process owns and never closes.
        unsafe {
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
}

/// Kills `pid` outright: `SIGKILL`, or `TerminateProcess` on Windows. A pid
/// already gone is not an error.
pub fn kill(pid: u32) {
    imp::kill(pid)
}

/// Keeps a console child from opening a console window of its own, which every
/// one does under a GUI app with no console to inherit.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows PowerShell 5.1 with no window, ready for its script's arguments.
/// By full path, since a `PATH` some tool rewrote can lack it. System32 leads
/// its own `PATH`, or a script's `tar` can be Git's GNU tar, which takes the
/// `C:` in a path for a host. No `PSModulePath`: under a pwsh 7 parent it
/// inherits pwsh's and then fails to autoload `Expand-Archive` and the like,
/// and with none set it builds its own.
#[cfg(windows)]
pub fn powershell() -> tokio::process::Command {
    let system = system32();
    let home = system.join("WindowsPowerShell").join("v1.0");
    let exe = home.join("powershell.exe");
    let mut command = tokio::process::Command::new(if exe.is_file() { exe } else { "powershell".into() });
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(path) = std::env::join_paths([system, home].into_iter().chain(std::env::split_paths(&path))) {
        command.env("PATH", path);
    }
    command
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass"])
        .env_remove("PSModulePath")
        .creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(windows)]
pub fn system32() -> std::path::PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), std::path::PathBuf::from).join("System32")
}

/// Kills `pid` and every process under it, which Unix gets from a process
/// group. Walked while `pid` lives: an orphan names a dead parent the walk
/// cannot vouch for, so killing the root first strands its children.
/// Blocking, a process snapshot; off the runtime's threads in async code.
pub fn kill_tree(pid: u32) {
    for pid in crate::local_servers::descendants(pid) {
        kill(pid);
    }
}

/// Bytes `pid` and every process under it have read and written so far,
/// sockets included: a number that moves while an installer downloads. `None`
/// where no process in the tree could be read, as on a Mac, which keeps no
/// such count for us. Blocking, like [`kill_tree`].
pub fn tree_io_bytes(pid: u32) -> Option<u64> {
    let read: Vec<u64> = crate::local_servers::descendants(pid).into_iter().filter_map(imp::io_bytes).collect();
    (!read.is_empty()).then(|| read.iter().sum())
}

/// A security descriptor granting this process's user, and nobody else, full
/// access: a named pipe's default ACL also lets Everyone read, where the unix
/// socket sits in a `0700` directory. Freed on drop.
#[cfg(windows)]
pub struct OwnerOnly(windows_sys::Win32::Security::PSECURITY_DESCRIPTOR);

#[cfg(windows)]
impl OwnerOnly {
    /// Reads this process's user off its token and grants that SID alone.
    pub fn new() -> std::io::Result<Self> {
        use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
        use windows_sys::Win32::Security::Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let fail = std::io::Error::last_os_error;
        // SAFETY: every handle and buffer is checked, sized by the call that
        // fills it, and released before return.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(fail());
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
            // u64s, for TOKEN_USER's alignment.
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            let read = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
            CloseHandle(token);
            if read == 0 {
                return Err(fail());
            }
            let user = &*buf.as_ptr().cast::<TOKEN_USER>();
            let mut sid = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
                return Err(fail());
            }
            let sid_len = (0..).take_while(|&i| *sid.add(i) != 0).count();
            let sid_text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, sid_len));
            LocalFree(sid.cast());
            // Protected DACL, one ACE: generic all to this user.
            let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid_text})").encode_utf16().chain([0]).collect();
            let mut descriptor = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(fail());
            }
            Ok(Self(descriptor))
        }
    }

    /// `SECURITY_ATTRIBUTES` pointing at this descriptor, valid while it lives.
    pub fn attributes(&self) -> windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
        windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows_sys::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

// SAFETY: the descriptor is never written after it is made, only read by the
// calls that create pipe instances.
#[cfg(windows)]
unsafe impl Send for OwnerOnly {}
#[cfg(windows)]
unsafe impl Sync for OwnerOnly {}

#[cfg(windows)]
impl Drop for OwnerOnly {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { windows_sys::Win32::Foundation::LocalFree(self.0) };
    }
}

/// `tokio::fs::canonicalize`, minus the `\\?\` prefix Windows puts on every
/// answer. Left on, a project read `\\?\C:\work\demo` and matched no path
/// git or a reader writes. `dunce::canonicalize` is the same for sync code.
pub async fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<std::path::PathBuf> {
    tokio::fs::canonicalize(path).await.map(|real| dunce::simplified(&real).to_path_buf())
}

/// The executable `pid` runs, where this user may ask.
#[cfg(windows)]
pub fn image_of(pid: u32) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is checked and closed; `len` is the buffer's size.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]).into())
    }
}

/// `(volume, file index)`: NTFS's own name for a file, which a rename keeps
/// and a different file never shares. Std has no stable one on Windows.
#[cfg(windows)]
pub fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};

    // No access asked and every sharing mode granted: a stamp must never
    // refuse, or be refused by, the writer.
    let file = std::fs::OpenOptions::new().access_mode(0).share_mode(7).open(path).ok()?;
    // SAFETY: the handle lives as long as `file`; the out struct is a local.
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        (GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0).then(|| {
            (
                u64::from(info.dwVolumeSerialNumber),
                (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            )
        })
    }
}

/// Sets Unix permission bits. A no-op on Windows, where a file under the
/// user's profile is already readable by that user and administrators alone.
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    imp::set_mode(path, mode)
}

/// The permission bits, or `0o700` on Windows, which has none to read and
/// whose profile directories are private by default.
pub fn mode(meta: &std::fs::Metadata) -> u32 {
    imp::mode(meta)
}

/// Whether this process runs as root. Never on Windows, where the question
/// Chromium's sandbox asks has no equivalent.
pub fn is_root() -> bool {
    imp::is_root()
}

/// The machine's host name, empty where it cannot be read.
pub fn hostname() -> String {
    imp::hostname()
}

/// Gives a process with no console a hidden one, for its console children to
/// share. The release app is a GUI binary, so it and its `--serve` start with
/// none, and every `git`, `gh` or agent they ran then opened a console window
/// of its own. Keeps the stdout and stderr it was started with, the server's
/// log. A dev build is a console binary and already has one.
#[cfg(windows)]
pub fn hidden_console() {
    use windows_sys::Win32::System::Console::{
        AllocConsole, GetConsoleWindow, GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    /// `ALLOC_CONSOLE_OPTIONS`, which windows-sys does not spell yet.
    #[repr(C)]
    struct Options {
        mode: i32,
        use_show_window: i32,
        show_window: u16,
    }
    const ALLOC_CONSOLE_MODE_NO_WINDOW: i32 = 2;
    type AllocWithOptions = unsafe extern "system" fn(*const Options, *mut i32) -> i32;

    // SAFETY: plain Win32 calls; the looked-up symbol is called with the
    // signature Microsoft documents for it.
    unsafe {
        if !GetConsoleWindow().is_null() {
            return;
        }
        let (out, err) = (GetStdHandle(STD_OUTPUT_HANDLE), GetStdHandle(STD_ERROR_HANDLE));
        // Windows 11 24H2 and Server 2025 make one with no window at all.
        // Looked up, since naming it would stop the app loading on older ones.
        let kernel32 = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
        let made = match GetProcAddress(kernel32, c"AllocConsoleWithOptions".as_ptr().cast()) {
            Some(found) => {
                let alloc: AllocWithOptions = std::mem::transmute(found);
                let options = Options { mode: ALLOC_CONSOLE_MODE_NO_WINDOW, use_show_window: 0, show_window: 0 };
                let mut result = 0;
                alloc(&options, &mut result) >= 0
            }
            None => false,
        };
        // Older Windows: an ordinary console, hidden as soon as it exists.
        if !made && AllocConsole() != 0 {
            let window = GetConsoleWindow();
            if !window.is_null() {
                ShowWindow(window, SW_HIDE);
            }
        }
        SetStdHandle(STD_OUTPUT_HANDLE, out);
        SetStdHandle(STD_ERROR_HANDLE, err);
    }
}

/// Windows refuses to rename over an `.exe` that is running — a `dray` an
/// agent is in the middle of — but will rename the running one itself. So it
/// moves aside first, and is deleted once nothing runs it: now, or by
/// [`sweep_aside`] at a later launch.
#[cfg(windows)]
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
pub fn replace_running(from: &Path, to: &Path) -> std::io::Result<()> {
    let dir = to.parent().expect("names a file in a directory");
    // Unique past pid reuse: an aside a reused pid left running would
    // otherwise block this rename.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let aside = dir.join(format!("{ASIDE}{}.{stamp}", std::process::id()));
    let moved = to.exists() && std::fs::rename(to, &aside).is_ok();
    if let Err(e) = std::fs::rename(from, to) {
        if moved {
            let _ = std::fs::rename(&aside, to);
        }
        return Err(e);
    }
    if moved {
        let _ = std::fs::remove_file(&aside);
    }
    Ok(())
}

/// What [`replace_running`] names a file it moved aside.
#[cfg(windows)]
const ASIDE: &str = ".dray.old.";

/// Deletes what [`replace_running`] moved aside in `dir` and nothing runs any
/// more. One still running stays for the next sweep.
#[cfg(windows)]
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
pub fn sweep_aside(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(ASIDE) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The reader's own `PATH`, which Windows keeps in the registry under
/// `HKCU\Environment` rather than in any shell's rc file.
#[cfg(windows)]
pub mod user_path {
    use std::path::Path;
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    /// Appends `dir` to the user `PATH` unless an entry already names it, and
    /// tells running programs so: Explorer then hands the new `PATH` to every
    /// terminal opened after, where an already-open one keeps its own.
    pub fn ensure(dir: &Path) -> Result<(), String> {
        ensure_in("Environment", dir).map(|changed| {
            if changed {
                broadcast();
            }
        })
    }

    /// The machine's `PATH`, then the user's, as a program started now would get
    /// them. Read here rather than through PowerShell, which refuses to where
    /// it runs in constrained language. `None` where neither could be read.
    pub fn stored() -> Option<String> {
        const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        let read = |root, subkey| Key::open_as(root, subkey, KEY_READ).and_then(|key| key.read("Path")).ok();
        let (machine, user) = (read(HKEY_LOCAL_MACHINE, MACHINE), read(HKEY_CURRENT_USER, "Environment"));
        if machine.is_none() && user.is_none() {
            return None;
        }
        let paths: Vec<String> = [machine, user].into_iter().flatten().map(|(path, _)| expand(&path)).collect();
        Some(paths.join(";"))
    }

    /// [`ensure`] against any subkey of `HKCU`, answering whether it wrote.
    pub(super) fn ensure_in(subkey: &str, dir: &Path) -> Result<bool, String> {
        let dir = dir.to_str().ok_or("the folder's path is not UTF-16 clean")?;
        let key = Key::open(subkey)?;
        let (current, kind) = key.read("Path")?;
        let Some(next) = with_entry(&current, dir, expand) else {
            return Ok(false);
        };
        key.write("Path", &next, kind)?;
        Ok(true)
    }

    /// `path` with `dir` appended, or `None` where an entry names it already,
    /// compared as Windows would: case aside, `%VARS%` expanded, a trailing
    /// separator ignored.
    pub(super) fn with_entry(path: &str, dir: &str, expand: impl Fn(&str) -> String) -> Option<String> {
        let norm = |s: &str| expand(s.trim()).trim_end_matches(['\\', '/']).to_lowercase();
        let want = norm(dir);
        if path.split(';').any(|entry| norm(entry) == want) {
            return None;
        }
        let kept = path.trim_end_matches(';');
        Some(if kept.is_empty() { dir.to_string() } else { format!("{kept};{dir}") })
    }

    fn expand(s: &str) -> String {
        let src = wide(s);
        let mut buf = vec![0u16; 32_768];
        // SAFETY: both buffers live across the call and `buf`'s length is passed.
        let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 || n as usize > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..n as usize - 1])
    }

    fn broadcast() {
        let what = wide("Environment");
        let mut result = 0usize;
        // SAFETY: `what` outlives the call, which copies it across processes.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                what.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                5000,
                &mut result,
            );
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Key(HKEY);

    impl Key {
        fn open(subkey: &str) -> Result<Self, String> {
            Self::open_as(HKEY_CURRENT_USER, subkey, KEY_READ | KEY_WRITE)
        }

        fn open_as(root: HKEY, subkey: &str, access: u32) -> Result<Self, String> {
            let name = wide(subkey);
            let mut key: HKEY = std::ptr::null_mut();
            // SAFETY: `name` is NUL-terminated and `key` is written on success.
            let rc = unsafe { RegOpenKeyExW(root, name.as_ptr(), 0, access, &mut key) };
            if rc != 0 {
                return Err(format!("could not open {subkey} ({rc})"));
            }
            Ok(Self(key))
        }

        /// The value as stored, `%VARS%` unexpanded, and its type. An absent
        /// value reads as empty, to be written as `REG_EXPAND_SZ` like the
        /// one Windows makes.
        fn read(&self, value: &str) -> Result<(String, u32), String> {
            let name = wide(value);
            let (mut kind, mut size) = (0u32, 0u32);
            // SAFETY: a null data pointer asks for the size alone.
            let rc = unsafe {
                RegQueryValueExW(self.0, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut size)
            };
            if rc == ERROR_FILE_NOT_FOUND {
                return Ok((String::new(), REG_EXPAND_SZ));
            }
            if rc != 0 {
                return Err(format!("could not read {value} ({rc})"));
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Err(format!("{value} is not a string (type {kind})"));
            }
            let mut buf = vec![0u16; (size as usize).div_ceil(2)];
            // SAFETY: `buf` holds `size` bytes, the length just reported.
            let rc = unsafe {
                RegQueryValueExW(
                    self.0,
                    name.as_ptr(),
                    std::ptr::null(),
                    &mut kind,
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if rc != 0 {
                return Err(format!("could not read {value} ({rc})"));
            }
            buf.truncate((size as usize) / 2);
            while buf.last() == Some(&0) {
                buf.pop();
            }
            Ok((String::from_utf16_lossy(&buf), kind))
        }

        fn write(&self, value: &str, data: &str, kind: u32) -> Result<(), String> {
            let name = wide(value);
            let data = wide(data);
            // SAFETY: `data` is NUL-terminated and its byte length is passed.
            let rc = unsafe {
                RegSetValueExW(self.0, name.as_ptr(), 0, kind, data.as_ptr().cast(), (data.len() * 2) as u32)
            };
            if rc != 0 {
                return Err(format!("could not write {value} ({rc})"));
            }
            Ok(())
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: opened by `Key::open`, closed once here.
            unsafe { RegCloseKey(self.0) };
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::path::Path;

    pub fn pid_alive(pid: u32) -> bool {
        // SAFETY: signal 0 delivers nothing; it only checks the pid.
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    pub fn kill(pid: u32) {
        // SAFETY: plain signal delivery.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    }

    /// `rchar` plus `wchar` off Linux's `/proc/<pid>/io`, which count socket
    /// reads too. A Mac has no file to read.
    pub fn io_bytes(pid: u32) -> Option<u64> {
        let io = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
        let field = |name: &str| io.lines().find_map(|l| l.strip_prefix(name)?.trim().parse::<u64>().ok());
        Some(field("rchar:")? + field("wchar:")?)
    }

    pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }

    pub fn mode(meta: &std::fs::Metadata) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o777
    }

    pub fn is_root() -> bool {
        // SAFETY: no arguments, no failure mode.
        unsafe { libc::geteuid() == 0 }
    }

    pub fn hostname() -> String {
        let mut buf = [0u8; 256];
        // SAFETY: the buffer is writable for its whole length.
        if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
            return String::new();
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }
}

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_TERMINATE,
    };

    pub fn pid_alive(pid: u32) -> bool {
        // SAFETY: the handle is checked and closed; the out pointer is a local.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                // Access denied still means a process holds the pid.
                return std::io::Error::last_os_error().raw_os_error() == Some(5);
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(handle, &mut code) != 0;
            CloseHandle(handle);
            ok && code == STILL_ACTIVE as u32
        }
    }

    pub fn kill(pid: u32) {
        // SAFETY: the handle is checked and closed.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }

    /// Every byte the process moved through `ReadFile`, `WriteFile` and the
    /// rest, sockets included.
    pub fn io_bytes(pid: u32) -> Option<u64> {
        use windows_sys::Win32::System::Threading::{GetProcessIoCounters, IO_COUNTERS};
        // SAFETY: the handle is checked and closed; the out struct is a local.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut io: IO_COUNTERS = std::mem::zeroed();
            let ok = GetProcessIoCounters(handle, &mut io) != 0;
            CloseHandle(handle);
            ok.then(|| io.ReadTransferCount + io.WriteTransferCount + io.OtherTransferCount)
        }
    }

    pub fn set_mode(_: &Path, _: u32) -> std::io::Result<()> {
        Ok(())
    }

    pub fn mode(_: &std::fs::Metadata) -> u32 {
        0o700
    }

    pub fn is_root() -> bool {
        false
    }

    pub fn hostname() -> String {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    /// What cli.rs does: a temp file beside, renamed over the target.
    fn put(dir: &std::path::Path, dest: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        let tmp = dir.join(".dray.tmp");
        std::fs::write(&tmp, bytes)?;
        super::replace_running(&tmp, dest)
    }

    /// A `dray` an agent is running holds its file open, which is what the
    /// move-aside in `replace_running` gets past.
    #[test]
    fn replaces_a_running_exe() {
        let dir = std::env::temp_dir().join(format!("dray-cli-run-{}", std::process::id()));
        let dest = dir.join("dray.exe");
        let ping = std::env::var("SystemRoot").unwrap() + r"\System32\PING.EXE";
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(&ping, &dest).unwrap();
        let mut running = std::process::Command::new(&dest)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let outcome = put(&dir, &dest, b"new");
        running.kill().unwrap();
        running.wait().unwrap();

        outcome.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        // The old file, freed now, goes at the next sweep.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "moved aside while running");
        super::sweep_aside(&dir);
        put(&dir, &dest, b"newer").unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    mod user_path {
        use crate::platform::user_path::{ensure_in, with_entry};
        use std::path::Path;

        fn no_vars(s: &str) -> String {
            s.replace("%USERPROFILE%", r"C:\Users\me")
        }

        #[test]
        fn appends_a_missing_folder() {
            let next = with_entry(r"C:\a;C:\b", r"C:\Users\me\.local\bin", no_vars);
            assert_eq!(next.as_deref(), Some(r"C:\a;C:\b;C:\Users\me\.local\bin"));
            assert_eq!(with_entry("", r"C:\x", no_vars).as_deref(), Some(r"C:\x"));
            assert_eq!(with_entry(r"C:\a;", r"C:\x", no_vars).as_deref(), Some(r"C:\a;C:\x"));
        }

        #[test]
        fn leaves_a_folder_named_any_way() {
            let dir = r"C:\Users\me\.local\bin";
            for path in [
                r"C:\a;c:\users\ME\.local\bin",
                r"C:\Users\me\.local\bin\;C:\a",
                r"%USERPROFILE%\.local\bin",
                r" C:\Users\me\.local\bin ",
            ] {
                assert_eq!(with_entry(path, dir, no_vars), None, "{path}");
            }
        }

        /// The registry half, against a scratch key rather than the reader's
        /// own `PATH`.
        #[test]
        fn writes_the_registry_once() {
            let sub = format!("Software\\DrayTest\\cli-{}", std::process::id());
            let status = std::process::Command::new("reg")
                .args(["add", &format!("HKCU\\{sub}"), "/v", "Path", "/t", "REG_EXPAND_SZ", "/d", r"%SystemRoot%;C:\a", "/f"])
                .output()
                .unwrap()
                .status;
            assert!(status.success());

            let dir = Path::new(r"C:\dray-test\bin");
            assert!(ensure_in(&sub, dir).unwrap(), "missing: written");
            assert!(!ensure_in(&sub, dir).unwrap(), "present: left alone");

            let out = std::process::Command::new("reg")
                .args(["query", &format!("HKCU\\{sub}"), "/v", "Path"])
                .output()
                .unwrap();
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            let _ = std::process::Command::new("reg").args(["delete", r"HKCU\Software\DrayTest", "/f"]).output();
            assert!(out.contains("REG_EXPAND_SZ"), "{out}");
            assert!(out.contains(r"%SystemRoot%;C:\a;C:\dray-test\bin"), "{out}");
        }
    }
}
