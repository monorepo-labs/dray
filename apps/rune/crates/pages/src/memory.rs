//! How much memory the engine's processes use together, as Chromium counts its own on each system:
//! the physical footprint on a Mac, which is Activity Monitor's figure and has the graphics memory in
//! it, and what is a process's alone, swapped out or not, on Linux and Windows. Linux keeps what a
//! process holds on a graphics card apart, so that is added there.

use system::{children, is_engine, used};

/// The bytes the engine and every process under it use. `None` where none runs, or the system won't
/// say. It asks about each of them, so never on the UI thread.
pub fn memory() -> Option<u64> {
    let children = children();
    let mut engine = children(std::process::id());
    engine.retain(|pid| is_engine(*pid));
    // One that ended meanwhile has given its memory back.
    let used: Vec<u64> = family(engine, children).into_iter().filter_map(used).collect();
    (!used.is_empty()).then(|| used.iter().sum())
}

/// `found` and every process under them.
fn family(mut found: Vec<u32>, children: impl Fn(u32) -> Vec<u32>) -> Vec<u32> {
    let mut at = 0;
    while let Some(pid) = found.get(at).copied() {
        let new: Vec<u32> = children(pid).into_iter().filter(|c| !found.contains(c)).collect();
        found.extend(new);
        at += 1;
    }
    found
}

/// Who started whom, off one look at all of them.
#[cfg(any(target_os = "linux", windows))]
fn among(links: Vec<(u32, u32)>) -> impl Fn(u32) -> Vec<u32> {
    move |parent| {
        let its = links.iter().filter(|(_, of)| *of == parent);
        its.map(|(pid, _)| *pid).collect()
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    pub fn children() -> impl Fn(u32) -> Vec<u32> {
        let all = fs::read_dir("/proc").into_iter().flatten().flatten();
        let pids = all.filter_map(|e| e.file_name().to_str()?.parse().ok());
        super::among(pids.filter_map(|pid| Some((pid, parent(pid)?))).collect())
    }

    fn parent(pid: u32) -> Option<u32> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name before it may hold anything.
        stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
    }

    pub fn is_engine(pid: u32) -> bool {
        let exe = fs::read_link(format!("/proc/{pid}/exe")).ok();
        let name = exe.and_then(|exe| Some(exe.file_name()?.to_str()?.to_string()));
        name.is_some_and(|name| name.starts_with("opencode-browser-engine"))
    }

    /// Not off `smaps_rollup`, for which the system goes over every page of the process.
    pub fn used(pid: u32) -> Option<u64> {
        Some(private(&fs::read_to_string(format!("/proc/{pid}/status")).ok()?)? + graphics(pid))
    }

    /// What it holds on graphics cards, where the driver says.
    fn graphics(pid: u32) -> u64 {
        let files = fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten();
        let cards = files.filter(|f| fs::read_link(f.path()).is_ok_and(|to| to.starts_with("/dev/dri")));
        let told = cards.filter_map(|f| {
            let info = Path::new("/proc")
                .join(pid.to_string())
                .join("fdinfo")
                .join(f.file_name());
            held(&fs::read_to_string(info).ok()?)
        });
        // A file opened once and handed on tells the same again.
        told.collect::<HashMap<_, _>>().values().sum()
    }

    /// A card's client, and the bytes it holds there (the kernel's `drm-usage-stats`).
    pub fn held(info: &str) -> Option<(String, u64)> {
        let line = |name: &str| info.lines().find_map(|l| l.strip_prefix(name));
        let sum = |name: &str| {
            let regions = info.lines().filter_map(|l| l.strip_prefix(name)?.split_once(':'));
            let bytes = regions.filter_map(|(_, held)| {
                let mut held = held.split_whitespace();
                let count: u64 = held.next()?.parse().ok()?;
                match held.next() {
                    None => Some(count),
                    Some("KiB") => Some(count << 10),
                    Some("MiB") => Some(count << 20),
                    Some(_) => None,
                }
            });
            bytes.sum::<u64>()
        };
        let client = format!("{}{}", line("drm-pdev:").unwrap_or_default(), line("drm-client-id:")?);
        // The second is the first's older name.
        Some((
            client,
            [sum("drm-resident-"), sum("drm-memory-")]
                .into_iter()
                .find(|b| *b > 0)?,
        ))
    }

    pub fn private(status: &str) -> Option<u64> {
        let kb = |name: &str| {
            let line = status.lines().find_map(|line| line.strip_prefix(name))?;
            line.split_whitespace().next()?.parse::<u64>().ok()
        };
        Some((kb("RssAnon:")? + kb("VmSwap:").unwrap_or(0)) * 1024)
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::mem::{size_of_val, zeroed};

    /// Far more than the engine ever starts.
    const MOST: usize = 1024;

    pub fn children() -> impl Fn(u32) -> Vec<u32> {
        |parent| {
            let mut pids = [0 as libc::pid_t; MOST];
            // SAFETY: it writes no further than the size it is given.
            unsafe {
                libc::proc_listchildpids(
                    parent as libc::pid_t,
                    pids.as_mut_ptr().cast(),
                    size_of_val(&pids) as libc::c_int,
                )
            };
            pids.into_iter().filter(|pid| *pid > 0).map(|pid| pid as u32).collect()
        }
    }

    pub fn is_engine(pid: u32) -> bool {
        let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: as above.
        let len = unsafe { libc::proc_pidpath(pid as libc::c_int, path.as_mut_ptr().cast(), path.len() as u32) };
        let path = String::from_utf8_lossy(&path[..usize::try_from(len).unwrap_or(0)]);
        // The first becomes the second as it starts.
        path.ends_with("/opencode-browser-engine") || path.ends_with("/Dray Browser")
    }

    pub fn used(pid: u32) -> Option<u64> {
        // SAFETY: the struct is plain numbers, and the flavor is the one it is for.
        let (told, info) = unsafe {
            let mut info: libc::rusage_info_v2 = zeroed();
            let told = libc::proc_pid_rusage(pid as libc::c_int, libc::RUSAGE_INFO_V2, (&raw mut info).cast());
            (told, info)
        };
        (told == 0).then_some(info.ri_phys_footprint)
    }
}

#[cfg(windows)]
mod system {
    use std::mem::{size_of, zeroed};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// The engine's own alone: Windows gives the number of a process that ended to another, whose
    /// children would seem to be a stranger's.
    pub fn children() -> impl Fn(u32) -> Vec<u32> {
        let mut links = Vec::new();
        // SAFETY: the snapshot is checked and closed, and the entry says its size.
        unsafe {
            let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if all != INVALID_HANDLE_VALUE {
                let mut entry: PROCESSENTRY32W = zeroed();
                entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
                let mut more = Process32FirstW(all, &mut entry) != 0;
                while more {
                    let name = String::from_utf16_lossy(&entry.szExeFile);
                    if name.to_ascii_lowercase().starts_with("opencode-browser-engine") {
                        links.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    }
                    more = Process32NextW(all, &mut entry) != 0;
                }
                CloseHandle(all);
            }
        }
        super::among(links)
    }

    /// [`children`] lists nothing else.
    pub fn is_engine(_pid: u32) -> bool {
        true
    }

    pub fn used(pid: u32) -> Option<u64> {
        // SAFETY: the handle is checked and closed, and the counters are given with their size.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut told: PROCESS_MEMORY_COUNTERS_EX = zeroed();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let ok = K32GetProcessMemoryInfo(process, (&raw mut told).cast(), size) != 0;
            CloseHandle(process);
            ok.then_some(told.PrivateUsage as u64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_is_everyone_under_it_and_no_one_else() {
        let links = [(2, 1), (3, 2), (4, 3), (5, 2), (6, 1), (7, 6)];
        let children = |parent| links.iter().filter(|l| l.1 == parent).map(|l| l.0).collect();
        assert_eq!(family(vec![2], children), [2, 3, 5, 4]);
        assert!(family(Vec::new(), children).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_a_process_alone_is_counted_swapped_out_or_not() {
        let status = "Name:\tx\nVmRSS:\t  900 kB\nRssAnon:\t  500 kB\nRssFile:\t  300 kB\nRssShmem:\t  100 kB\nVmSwap:\t   24 kB\n";
        assert_eq!(system::private(status), Some(524 * 1024));
        // A kernel's thread has none.
        assert_eq!(system::private("Name:\tkthreadd\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_graphics_card_says_what_is_held_there() {
        let amd = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t42\n\
            drm-total-vram:\t900 MiB\ndrm-resident-vram:\t640 MiB\ndrm-resident-gtt:\t2048 KiB\n\
            drm-memory-vram:\t655360 KiB\ndrm-engine-gfx:\t12 ns\n";
        assert_eq!(
            system::held(amd),
            Some(("\t0000:03:00.0\t42".into(), 642 * 1024 * 1024))
        );
        let older = "drm-client-id:\t7\ndrm-memory-vram:\t10 KiB\ndrm-memory-gtt:\t5 KiB\n";
        assert_eq!(system::held(older), Some(("\t7".into(), 15 * 1024)));
        // One that keeps no count, and a file that is no card's.
        assert_eq!(system::held("drm-driver:\tx\ndrm-client-id:\t7\n"), None);
        assert_eq!(system::held("pos:\t0\nflags:\t02\n"), None);
    }

    /// This process has children of its own and no engine.
    #[cfg(unix)]
    #[test]
    fn a_child_is_found_and_only_an_engine_is_measured() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let (found, measured) = (children()(std::process::id()), used(child.id()));
        let all = memory();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.contains(&child.id()));
        assert!(measured.is_some_and(|bytes| bytes > 0));
        assert_eq!(all, None);
    }
}
