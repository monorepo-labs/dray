//! Gives back what reading transcripts ahead leaves behind. Each is parsed into
//! many times its size and dropped again, and an allocator holds on to that:
//! 55 MB on Linux after 42 long ones, over copies of 11.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// How long the work has to be over: reads ahead come in bursts, and what the
/// next one needs is best left in place.
const QUIET: Duration = Duration::from_secs(1);

static JOBS: AtomicU64 = AtomicU64::new(0);

/// Notes that a job begins, for its [`Job::done`].
pub fn job() -> Job {
    Job(JOBS.fetch_add(1, Relaxed) + 1)
}

pub struct Job(u64);

impl Job {
    /// Waits, on the job's own thread, and gives freed memory back unless
    /// another job began.
    pub fn done(self) {
        std::thread::sleep(QUIET);
        if JOBS.load(Relaxed) == self.0 {
            give_back();
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_back() {
    // SAFETY: malloc_trim only walks glibc's own arenas, under their locks.
    unsafe { libc::malloc_trim(0) };
}

#[cfg(target_os = "macos")]
fn give_back() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: no zone means all of them, no goal as much as there is, under their locks.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos")))]
fn give_back() {}
