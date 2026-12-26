//! Windows Chromium opens by itself on a Mac: DevTools, and the panels that pick a file, a colour
//! or a printer. CEF's external pump does Chromium's work alone and leaves AppKit's events to the
//! program, so without this such a window draws once and then hears nothing: no key, no click, not
//! even on its close button.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSEventMask, NSEventModifierFlags, NSMenu, NSMenuItem,
    NSNormalWindowLevel, NSRunningApplication, NSView, NSWindow, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSDefaultRunLoopMode, NSString};

/// How soon an event is fetched while a window is open. Nothing wakes the main loop for one, and
/// with no window open there is none to fetch.
pub const EVERY: Duration = Duration::from_millis(8);
/// Work that lasts longer than this is a loop of AppKit's own: a panel, a menu, a drag.
const STUCK: Duration = Duration::from_millis(150);
/// How often the engine takes its turn from inside one.
const TURN_SECONDS: f64 = 0.016;

static ASKED_TO_QUIT: AtomicBool = AtomicBool::new(false);

type Turn = *mut (dyn FnMut() + 'static);

thread_local! {
    /// The running work's start and its turn, which is taken while it runs, so never inside itself.
    static WORK: Cell<Option<(Instant, Option<Turn>)>> = const { Cell::new(None) };
    /// How many windows were open at the last look.
    static OPEN: Cell<usize> = const { Cell::new(0) };
}

fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(MainThreadMarker::new().expect("windows are the main thread's"))
}

/// Once, after Chromium is up.
pub fn install() {
    let app = app();
    app.finishLaunching();
    app.setMainMenu(Some(&menu()));
    // SAFETY: a repeating timer on this thread's run loop, for as long as the thread lives. Common
    // modes are the ones AppKit's own loops run in.
    unsafe {
        let timer = CFRunLoopTimerCreate(
            std::ptr::null(),
            0.0,
            TURN_SECONDS,
            0,
            0,
            on_timer,
            std::ptr::null_mut(),
        );
        CFRunLoopAddTimer(CFRunLoopGetCurrent(), timer, kCFRunLoopCommonModes);
    }
}

/// Nobody sees it, but it is where AppKit looks up what ⌘W, ⌘C and the like do.
fn menu() -> Retained<NSMenu> {
    let mtm = MainThreadMarker::new().expect("windows are the main thread's");
    let shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
    let sub = NSMenu::new(mtm);
    for (title, action, key, mods) in [
        ("Close", sel!(performClose:), "w", NSEventModifierFlags::Command),
        ("Minimize", sel!(performMiniaturize:), "m", NSEventModifierFlags::Command),
        ("Undo", sel!(undo:), "z", NSEventModifierFlags::Command),
        ("Redo", sel!(redo:), "z", shift),
        ("Cut", sel!(cut:), "x", NSEventModifierFlags::Command),
        ("Copy", sel!(copy:), "c", NSEventModifierFlags::Command),
        ("Paste", sel!(paste:), "v", NSEventModifierFlags::Command),
        ("Select All", sel!(selectAll:), "a", NSEventModifierFlags::Command),
        ("Quit", sel!(drayQuit:), "q", NSEventModifierFlags::Command),
    ] {
        // SAFETY: each is an action of AppKit's or `DrayCefApplication`'s, taking its sender.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        item.setKeyEquivalentModifierMask(mods);
        sub.addItem(&item);
    }
    let main = NSMenu::new(mtm);
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&sub));
    main.addItem(&holder);
    main
}

/// The app this engine is for. None once it is gone.
fn dray() -> Option<Retained<NSRunningApplication>> {
    // SAFETY: takes nothing and can't fail.
    let pid = unsafe { libc::getppid() };
    // SAFETY: a class method that takes a `pid_t` and answers an app or nil.
    (pid > 1).then(|| unsafe { msg_send![NSRunningApplication::class(), runningApplicationWithProcessIdentifier: pid] }).flatten()
}

/// macOS wants the engine to quit, as it does of every program at log out.
pub fn ask_to_quit() {
    ASKED_TO_QUIT.store(true, Ordering::Relaxed);
}

pub fn asked_to_quit() -> bool {
    ASKED_TO_QUIT.load(Ordering::Relaxed)
}

/// ⌘Q in one of these windows means Dray, which asks its own question first. Not in a panel: that
/// stays above Dray's window, and so above the question. No Mac app quits from one.
pub fn quit_dray() {
    if open(&app()).iter().all(|w| w.level() == NSNormalWindowLevel) && let Some(dray) = dray() {
        dray.activateWithOptions(NSApplicationActivationOptions::empty());
        dray.terminate();
    }
}

/// The windows a person can use, so no tooltip and no menu.
fn open(app: &NSApplication) -> Vec<Retained<NSWindow>> {
    app.windows().iter().filter(|w| (w.isVisible() || w.isMiniaturized()) && w.canBecomeKeyWindow()).collect()
}

/// Hands every waiting event to its window. True while a window is open.
pub fn drain(max: usize) -> bool {
    let app = app();
    for _ in 0..max {
        // SAFETY: the mode is AppKit's own constant.
        let mode = unsafe { NSDefaultRunLoopMode };
        let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, None, mode, true) else { break };
        app.sendEvent(&event);
    }
    watch(&app)
}

/// Brings a new window to the front, and Dray back once the last one closed. macOS does neither
/// for a program that isn't in the Dock.
fn watch(app: &NSApplication) -> bool {
    let windows = open(app);
    let before = OPEN.replace(windows.len());
    if windows.len() > before {
        come_forward(app);
    } else if windows.is_empty() && before > 0 && app.isActive() && let Some(dray) = dray() {
        dray.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    !windows.is_empty()
}

fn come_forward(app: &NSApplication) {
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

/// Puts the window a browser's view is in before every other, and gives it the keyboard.
pub fn front(view: *mut c_void) {
    // SAFETY: CEF's handle of a browser with a window of its own is its `NSView`, alive while the
    // browser is. This is its thread.
    let Some(view) = (unsafe { view.cast::<NSView>().as_ref() }) else { return };
    let Some(window) = view.window() else { return };
    // To the Space the person is in, not them to the one it was left in.
    window.setCollectionBehavior(window.collectionBehavior() | NSWindowCollectionBehavior::MoveToActiveSpace);
    if window.isMiniaturized() {
        window.deminiaturize(None);
    }
    come_forward(&app());
    window.makeKeyAndOrderFront(None);
}

/// Takes every window off the screen and ends the panel that holds the main loop, if one does. For
/// when Dray is gone, and there is nobody left to answer.
pub fn dismiss() {
    let app = app();
    if app.modalWindow().is_some() {
        app.abortModal();
    }
    for window in open(&app) {
        // An open or save panel answers its page by this, as its own Cancel does.
        let cancel: bool = unsafe { msg_send![&window, respondsToSelector: sel!(cancel:)] };
        if cancel {
            let _: () = unsafe { msg_send![&window, cancel: std::ptr::null::<objc2::runtime::AnyObject>()] };
        }
        window.orderOut(None);
    }
}

/// Does `work`, with `turn` run from any loop of AppKit's inside it: else every page in the app
/// stands still for as long as a panel or a menu is open, and the engine doesn't hear Dray leave.
pub fn work(turn: &mut dyn FnMut(), work: impl FnOnce()) {
    // SAFETY: only the lifetime is erased; the pointer is cleared before `turn`'s borrow ends.
    let turn: Turn = unsafe { std::mem::transmute::<*mut (dyn FnMut() + '_), Turn>(turn) };
    let outer = WORK.replace(Some((Instant::now(), Some(turn))));
    work();
    WORK.set(outer);
}

extern "C-unwind" fn on_timer(_: *mut c_void, _: *mut c_void) {
    let Some((since, Some(turn))) = WORK.get() else { return };
    if since.elapsed() < STUCK {
        return;
    }
    WORK.set(Some((since, None)));
    // SAFETY: `work` is still on the stack below AppKit's loop, so `turn` is live, and it is taken
    // out above, so this is its only caller.
    unsafe { (*turn)() };
    watch(&app());
    WORK.set(Some((since, Some(turn))));
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddTimer(run_loop: *mut c_void, timer: *mut c_void, mode: *const c_void);
    fn CFRunLoopTimerCreate(
        alloc: *const c_void,
        first: f64,
        every: f64,
        flags: usize,
        order: isize,
        call: extern "C-unwind" fn(*mut c_void, *mut c_void),
        context: *mut c_void,
    ) -> *mut c_void;
}
