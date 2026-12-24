//! Chromium's work source on GTK's main loop, taken off it.
//!
//! Chromium's GLib pump attaches a source to the default context, GTK's own,
//! as it is made. That source's `prepare` answers "wait 0ms" while Chromium
//! runs no loop of its own (`MessagePumpGlib::HandlePrepare`), and under
//! `external_message_pump` it never runs one: every poll in the app returned
//! at once, a full core from the first tab to quit (#2659). Nothing is lost
//! with it. Its `check` says no for the same reason, so it never dispatches;
//! work comes through `on_schedule_message_pump_work` and `start_pump`. The
//! sources Chromium watches X11 and its other sockets with are apart from it
//! and stay.
//!
//! Chromium has since changed that 0 to -1. A CEF carrying the change has
//! nothing here to remove, and this module can go.

use gtk::glib::ffi;
use std::ffi::{c_void, CStr};
use std::ptr::null_mut;

/// Where GTK's main loop stands before CEF starts, for `remove_busy_since`.
/// Main thread.
pub(super) fn mark() -> u32 {
    unsafe { next_id(null_mut()) }
}

/// Destroys the sources libcef.so attached to GTK's main loop since `mark`
/// that keep a poll from sleeping. Main thread, where that loop dispatches
/// and frees its sources, so none goes while it is read.
pub(super) fn remove_busy_since(mark: u32) {
    unsafe {
        if destroy_busy(null_mut(), mark..next_id(null_mut()), in_libcef) == 0 {
            eprintln!("cef: no busy GLib source to remove");
        }
    }
}

/// The id the context gives its next source: they count up from 1.
unsafe fn next_id(context: *mut ffi::GMainContext) -> u32 {
    let probe = ffi::g_idle_source_new();
    let id = ffi::g_source_attach(probe, context);
    ffi::g_source_destroy(probe);
    ffi::g_source_unref(probe);
    id
}

type Prepare = unsafe extern "C" fn(*mut ffi::GSource, *mut i32) -> ffi::gboolean;

/// Destroys each source in `ids` whose `prepare` is `ours` and answers "not
/// ready, wait 0ms", and says how many. Its owner still holds a reference,
/// so its own destroy later is a no-op.
unsafe fn destroy_busy(
    context: *mut ffi::GMainContext,
    ids: std::ops::Range<u32>,
    ours: impl Fn(Prepare) -> bool,
) -> usize {
    let mut destroyed = 0;
    for id in ids {
        let source = ffi::g_main_context_find_source_by_id(context, id);
        if source.is_null() {
            continue;
        }
        let Some(prepare) = (*(*source).source_funcs).prepare.filter(|&p| ours(p)) else { continue };
        let mut timeout = -1;
        if prepare(source, &mut timeout) == ffi::GFALSE && timeout == 0 {
            ffi::g_source_destroy(source);
            destroyed += 1;
        }
    }
    destroyed
}

fn in_libcef(prepare: Prepare) -> bool {
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        libc::dladdr(prepare as *const c_void, &mut info) != 0
            && !info.dli_fname.is_null()
            && CStr::from_ptr(info.dli_fname).to_bytes().ends_with(b"/libcef.so")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn busy(_: *mut ffi::GSource, timeout: *mut i32) -> ffi::gboolean {
        *timeout = 0;
        ffi::GFALSE
    }

    unsafe extern "C" fn patient(_: *mut ffi::GSource, timeout: *mut i32) -> ffi::gboolean {
        *timeout = -1;
        ffi::GFALSE
    }

    unsafe fn attach(context: *mut ffi::GMainContext, prepare: Prepare) -> u32 {
        let funcs = Box::leak(Box::new(ffi::GSourceFuncs {
            prepare: Some(prepare),
            check: None,
            dispatch: None,
            finalize: None,
            closure_callback: None,
            closure_marshal: None,
        }));
        let source = ffi::g_source_new(funcs, std::mem::size_of::<ffi::GSource>() as u32);
        let id = ffi::g_source_attach(source, context);
        ffi::g_source_unref(source);
        id
    }

    #[test]
    fn only_our_busy_source_goes() {
        unsafe {
            let context = ffi::g_main_context_new();
            let before = attach(context, busy);
            let first = next_id(context);
            let spins = attach(context, busy);
            let waits = attach(context, patient);
            let range = first..next_id(context);
            let there = |id| !ffi::g_main_context_find_source_by_id(context, id).is_null();

            assert_eq!(destroy_busy(context, range.clone(), |_| false), 0, "another library's source stays");
            assert!(there(spins));
            assert_eq!(destroy_busy(context, range, |_| true), 1);
            assert!(!there(spins));
            assert!(there(waits) && there(before));
            ffi::g_main_context_unref(context);
        }
    }
}
