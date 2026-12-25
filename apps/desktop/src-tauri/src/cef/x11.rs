//! A tab's view on Linux: the X11 window CEF makes as a child of the main
//! window's, moved, shown and hidden here through Xlib. The Mac's `NSView`
//! calls in `cef.rs` have one counterpart each below.
//!
//! **X11 alone.** CEF's Linux windowed host parents into an X window id and
//! nothing else, which is why `main.rs` forces GDK onto X11 (XWayland on a
//! Wayland desktop) and Chromium is told `ozone-platform=x11` too.
//!
//! **Tabs live in a frame of ours, not in the main window itself.** tao gives
//! that window a 32-bit ARGB visual, transparent or not, and CEF creates its
//! window at the default depth with no colormap — which X refuses with
//! `BadMatch`, so CEF handed back the id of a window that never existed.
//! The frame is a 24-bit child of the main window with a colormap of its
//! own; it sits on the pane's rect and every tab fills it, while a tab not
//! on screen is parked off its edge as on the Mac.
//!
//! Every call goes through GDK's own Xlib connection inside an error trap.
//! A tab's window can be gone by the time a call lands — CEF destroys it on
//! close — and GDK's default handler answers an unexpected `BadWindow` by
//! ending the process.
//!
//! Main thread only, like every GTK call.

use super::APP;
use gtk::glib;
use gtk::prelude::*;
use std::ffi::CStr;
use std::os::raw::{c_int, c_uchar, c_uint, c_ulong};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::Manager;
use x11::xlib;

/// The frame every tab is parented into, made on first use and kept for the
/// app's life. 0 until then.
static FRAME: AtomicU64 = AtomicU64::new(0);

/// The page's last rect in the main window, in X pixels, kept while the frame
/// is stowed.
static PAGE: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

/// Where tabs live: the main window's X window, and where its webview sits
/// inside it in X pixels.
struct Host {
    gdk: gdkx11::X11Display,
    display: *mut xlib::Display,
    window: xlib::Window,
    origin: (i32, i32),
    scale: f64,
}

fn host() -> Option<Host> {
    let window = APP.get()?.get_webview_window("main")?;
    let gtk_window = window.gtk_window().ok()?;
    let gdk_window = gtk_window.window()?;
    let gdk = gdk_window.display().downcast::<gdkx11::X11Display>().ok()?;
    let xwindow = gdk_window.downcast::<gdkx11::X11Window>().ok()?.xid();
    let display = unsafe { gdkx11::ffi::gdk_x11_display_get_xdisplay(gdk.as_ptr()) };
    // The webview fills the box tao puts in the window; with client-side
    // decorations the box is inset by the shadow, which this carries.
    let scale = gtk_window.scale_factor().max(1);
    let origin = window.default_vbox().map(|b| b.allocation()).map(|a| (a.x(), a.y())).unwrap_or((0, 0));
    Some(Host {
        gdk,
        display,
        window: xwindow,
        origin: (origin.0 * scale, origin.1 * scale),
        scale: scale as f64,
    })
}

/// Runs `f` on the display inside GDK's error trap, then flushes, so the
/// change reaches the server before Chromium's own connection acts on it.
fn with_display<T>(f: impl FnOnce(&Host) -> T) -> Option<T> {
    let host = host()?;
    host.gdk.error_trap_push();
    let out = f(&host);
    unsafe { xlib::XFlush(host.display) };
    host.gdk.error_trap_pop_ignored();
    Some(out)
}

/// The frame tabs are made in, and a size in window points turned into X
/// pixels: `(frame, width, height)`.
pub(super) fn frame_and_size(width: f64, height: f64) -> Option<(c_ulong, i32, i32)> {
    let frame = with_display(frame)??;
    let s = host()?.scale;
    Some((frame, ((width * s).round() as i32).max(1), ((height * s).round() as i32).max(1)))
}

/// The frame, made now if it is not yet: 24-bit TrueColor, its own colormap
/// and border pixel (both required once the visual differs from the
/// parent's), no background so a tab switch paints nothing in between.
/// Mapped from the start and stowed off-screen until a tab is shown.
fn frame(h: &Host) -> Option<c_ulong> {
    let made = FRAME.load(Ordering::Relaxed);
    if made != 0 {
        return Some(made);
    }
    unsafe {
        let screen = xlib::XDefaultScreen(h.display);
        let mut info: xlib::XVisualInfo = std::mem::zeroed();
        if xlib::XMatchVisualInfo(h.display, screen, 24, xlib::TrueColor, &mut info) == 0 {
            return None;
        }
        let root = xlib::XRootWindow(h.display, screen);
        let mut attrs: xlib::XSetWindowAttributes = std::mem::zeroed();
        attrs.colormap = xlib::XCreateColormap(h.display, root, info.visual, xlib::AllocNone);
        attrs.border_pixel = 0;
        attrs.background_pixmap = 0;
        let frame = xlib::XCreateWindow(
            h.display,
            h.window,
            -20000,
            0,
            800,
            600,
            0,
            24,
            xlib::InputOutput as c_uint,
            info.visual,
            xlib::CWColormap | xlib::CWBorderPixel | xlib::CWBackPixmap,
            &mut attrs,
        );
        if frame == 0 {
            return None;
        }
        xlib::XMapWindow(h.display, frame);
        // Made by the server before another connection names it.
        xlib::XSync(h.display, xlib::False);
        hold_presses(frame);
        FRAME.store(frame, Ordering::Relaxed);
        Some(frame)
    }
}

/// Puts the frame on a rect in window points and fills it with the tab.
pub(super) fn place(view: usize, x: f64, y: f64, width: f64, height: f64) {
    with_display(|h| unsafe {
        let Some(frame) = frame(h) else { return };
        let s = h.scale;
        let (w, hgt) = (((width * s).round() as c_uint).max(1), ((height * s).round() as c_uint).max(1));
        let (x, y) = (h.origin.0 + (x * s).round() as c_int, h.origin.1 + (y * s).round() as c_int);
        *PAGE.lock().unwrap() = Some((x, y, w as i32, hgt as i32));
        xlib::XMoveResizeWindow(h.display, frame, x, y, w, hgt);
        xlib::XMoveResizeWindow(h.display, view as xlib::Window, 0, 0, w, hgt);
    });
}

/// Takes the frame off the main window when no tab is on screen. Moved, not
/// unmapped, so a tab parked inside it for a recording stays viewable.
pub(super) fn stow() {
    with_display(|h| unsafe {
        let made = FRAME.load(Ordering::Relaxed);
        if made != 0 {
            xlib::XMoveWindow(h.display, made, -20000, 0);
        }
    });
}

/// Moves a tab's window off the frame's edge, keeping its size unless one is
/// given in X pixels: the Mac's park at x = -20000.
pub(super) fn park(view: usize, size: Option<(u32, u32)>) {
    with_display(|h| unsafe {
        match size {
            Some((w, hgt)) => {
                xlib::XMoveResizeWindow(h.display, view as xlib::Window, -20000, 0, w.max(1), hgt.max(1));
            }
            None => {
                xlib::XMoveWindow(h.display, view as xlib::Window, -20000, 0);
            }
        }
    });
}

/// The window's size in X pixels, `None` if it is gone.
pub(super) fn size(view: usize) -> Option<(u32, u32)> {
    attributes(view).map(|a| (a.width.max(0) as u32, a.height.max(0) as u32))
}

/// Whether the window is unmapped, which is the X11 reading of `isHidden`.
/// A window that is gone reads as hidden, so nothing tries to show it.
pub(super) fn is_hidden(view: usize) -> bool {
    attributes(view).map_or(true, |a| a.map_state == xlib::IsUnmapped)
}

fn attributes(view: usize) -> Option<xlib::XWindowAttributes> {
    with_display(|h| unsafe {
        let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
        (xlib::XGetWindowAttributes(h.display, view as xlib::Window, &mut attrs) != 0).then_some(attrs)
    })
    .flatten()
}

/// Maps or unmaps a tab's window. Unmapped, Chromium marks the widget
/// hidden and stops painting it, as it does for a hidden `NSView`.
pub(super) fn set_hidden(view: usize, hidden: bool) {
    with_display(|h| unsafe {
        if hidden {
            xlib::XUnmapWindow(h.display, view as xlib::Window);
        } else {
            xlib::XMapWindow(h.display, view as xlib::Window);
        }
    });
}

/// Whether X's input focus sits in `view` or a window under it — Chromium
/// focuses a child of the window CEF hands back, never that window itself.
pub(super) fn holds_focus(view: usize) -> bool {
    with_display(|h| unsafe {
        let mut focus: xlib::Window = 0;
        let mut revert: c_int = 0;
        xlib::XGetInputFocus(h.display, &mut focus, &mut revert);
        is_within(h.display, focus, view as xlib::Window)
    })
    .unwrap_or(false)
}

/// Walks `window`'s parents up to the root, looking for `ancestor`.
unsafe fn is_within(display: *mut xlib::Display, mut window: xlib::Window, ancestor: xlib::Window) -> bool {
    // `PointerRoot` and `None` are 1 and 0, neither a real window.
    for _ in 0..32 {
        if window <= 1 {
            return false;
        }
        if window == ancestor {
            return true;
        }
        let (mut root, mut parent) = (0, 0);
        let mut children: *mut xlib::Window = std::ptr::null_mut();
        let mut count: c_uint = 0;
        if xlib::XQueryTree(display, window, &mut root, &mut parent, &mut children, &mut count) == 0 {
            return false;
        }
        if !children.is_null() {
            xlib::XFree(children.cast());
        }
        if parent == root {
            return false;
        }
        window = parent;
    }
    false
}

/// Hands focus back to the app before a tab's window that holds it is hidden
/// or destroyed. Focus left in an unmapped window reverts to its parent's
/// parent at best, and at worst to nothing, where no chord reaches the
/// webview until a click — the same trap `refocus_webview` closes on the Mac.
pub(super) fn refocus_webview(view: usize) {
    if holds_focus(view) {
        focus_app();
    }
}

/// Calls `on_press` on the main thread after every left, middle or right
/// button press anywhere on the display, with where on the screen the
/// pointer was *at the press*: read here rather than when the main thread
/// gets to it, or a click on the composer followed by a quick move onto the
/// page would leave the page the keyboard. Only the root is asked, which no
/// client can destroy; this connection has no error trap, and a `BadWindow`
/// on it would end the process. Started once.
///
/// **This is click-to-focus, and nobody else provides it.** A tab's window
/// is a child of a foreign window, so a click on the page never moves X's
/// input focus — the window manager focuses top-level windows alone, and
/// Chromium asks it for nothing (watched: no `_NET_ACTIVE_WINDOW` on a
/// click). Keys then went on landing in the webview, and the reverse held
/// once the page had them: clicking the composer left them in the page.
/// CEF's own GTK sample moves focus from the host the same way. This is the
/// app's half, and `hold_presses` the page's. Raw XI2 events because they reach every client whoever holds the button's
/// selection — Chromium does, and only one client may — and grab nothing,
/// so a stalled main loop can never freeze the pointer.
pub(super) fn watch_presses(on_press: fn(i32, i32)) {
    std::thread::Builder::new()
        .name("cef-x11-presses".into())
        .spawn(move || unsafe {
            use x11::xinput2 as xi;
            // A connection of its own: GDK's belongs to the main thread.
            let display = xlib::XOpenDisplay(std::ptr::null());
            if display.is_null() {
                eprintln!("cef: no X display to watch clicks on");
                return;
            }
            let (mut opcode, mut event, mut error) = (0, 0, 0);
            if xlib::XQueryExtension(display, c"XInputExtension".as_ptr(), &mut opcode, &mut event, &mut error) == 0 {
                eprintln!("cef: no XInput2, so a click on the app will not take the keyboard back");
                return;
            }
            let mut bits = [0u8; 4];
            bits[(xi::XI_RawButtonPress / 8) as usize] |= 1 << (xi::XI_RawButtonPress % 8);
            let mut mask = xi::XIEventMask {
                deviceid: xi::XIAllMasterDevices,
                mask_len: bits.len() as c_int,
                mask: bits.as_mut_ptr(),
            };
            xi::XISelectEvents(display, xlib::XDefaultRootWindow(display), &mut mask, 1);
            xlib::XFlush(display);
            loop {
                let mut ev: xlib::XEvent = std::mem::zeroed();
                xlib::XNextEvent(display, &mut ev);
                let mut cookie = ev.generic_event_cookie;
                if cookie.type_ != xlib::GenericEvent || cookie.extension != opcode {
                    continue;
                }
                if xlib::XGetEventData(display, &mut cookie) == 0 {
                    continue;
                }
                // 1–3 alone: 4–7 are the wheel, and scrolling over the page
                // must not take the keyboard from the composer.
                let pressed = cookie.evtype == xi::XI_RawButtonPress
                    && (1..=3).contains(&(*(cookie.data as *const xi::XIRawEvent)).detail);
                xlib::XFreeEventData(display, &mut cookie);
                if pressed {
                    let (x, y) = pointer_on_root(display);
                    let _ = super::on_main(move || on_press(x, y));
                }
            }
        })
        .expect("cef click thread");
}

/// The pointer's position on the root window.
unsafe fn pointer_on_root(display: *mut xlib::Display) -> (i32, i32) {
    let (mut root, mut child) = (0, 0);
    let (mut rx, mut ry, mut x, mut y, mut mask) = (0, 0, 0, 0, 0);
    xlib::XQueryPointer(
        display,
        xlib::XDefaultRootWindow(display),
        &mut root,
        &mut child,
        &mut rx,
        &mut ry,
        &mut x,
        &mut y,
        &mut mask,
    );
    (rx, ry)
}

/// The deepest window at a point on the root, walked down from it. Inside
/// the caller's error trap: a window can be gone between two steps.
unsafe fn window_at(display: *mut xlib::Display, x: i32, y: i32) -> xlib::Window {
    let root = xlib::XDefaultRootWindow(display);
    let mut window = root;
    loop {
        let (mut dx, mut dy, mut child) = (0, 0, 0);
        if xlib::XTranslateCoordinates(display, root, window, x, y, &mut dx, &mut dy, &mut child) == 0 || child == 0 {
            return window;
        }
        window = child;
    }
}

/// Whether a point on the root is in the main window and off the page.
pub(super) fn on_app(x: i32, y: i32) -> bool {
    with_display(|h| unsafe {
        let frame = FRAME.load(Ordering::Relaxed);
        let leaf = window_at(h.display, x, y);
        is_within(h.display, leaf, h.window) && (frame == 0 || !is_within(h.display, leaf, frame))
    })
    .unwrap_or(false)
}

/// Gives the page the keyboard before it sees the press, for every left,
/// middle or right press on the frame.
///
/// **Before, never after.** A page that is moved the keyboard once it has the
/// press loses focus for a moment, and closes the dropdown that press opened
/// (#2681). So the press is held by a synchronous grab, as window managers
/// hold theirs, and let through once focus has moved. openbox focuses the
/// main window on every click, so this has to run on every press too.
///
/// On a thread and connection of its own, which wait on nothing of the app's:
/// the pointer is frozen while a press is held, and a stalled main loop must
/// not freeze it.
fn hold_presses(frame: xlib::Window) {
    std::thread::Builder::new()
        .name("cef-x11-focus".into())
        .spawn(move || unsafe {
            let display = xlib::XOpenDisplay(std::ptr::null());
            if display.is_null() {
                eprintln!("cef: no X display, so a click on the page will not take the keyboard");
                return;
            }
            for button in 1..=3 {
                xlib::XGrabButton(
                    display,
                    button,
                    xlib::AnyModifier,
                    frame,
                    xlib::False,
                    xlib::ButtonPressMask as c_uint,
                    xlib::GrabModeSync,
                    xlib::GrabModeAsync,
                    0,
                    0,
                );
            }
            loop {
                let mut ev: xlib::XEvent = std::mem::zeroed();
                xlib::XNextEvent(display, &mut ev);
                if ev.get_type() != xlib::ButtonPress {
                    continue;
                }
                focus_tab(display, frame, ev.button.subwindow);
                xlib::XAllowEvents(display, xlib::ReplayPointer, ev.button.time);
                xlib::XFlush(display);
            }
        })
        .expect("cef focus thread");
}

/// Moves X's input focus to Chromium's window inside `view`, a tab in the
/// frame. Not to `view` itself: CEF passes focus on from there, after the
/// press. The server is held throughout, so a closing tab's window cannot go
/// between the look and the call: this connection has no error trap.
///
/// **At least a millisecond after the press, and even where the page already
/// has focus.** A window manager may ask GTK to take focus for the same press,
/// and GTK does so late, stamped with the press's own time. X drops a request
/// older than the last focus change but not one from the same millisecond,
/// which took the page's focus back one click in twenty.
unsafe fn focus_tab(display: *mut xlib::Display, frame: xlib::Window, view: xlib::Window) {
    std::thread::sleep(Duration::from_millis(2));
    xlib::XGrabServer(display);
    if children(display, frame).contains(&view) {
        let page = children(display, view).last().copied().unwrap_or(view);
        let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
        let shown = xlib::XGetWindowAttributes(display, page, &mut attrs) != 0
            && attrs.map_state == xlib::IsViewable;
        if shown {
            xlib::XSetInputFocus(display, page, xlib::RevertToParent, xlib::CurrentTime);
        }
    }
    xlib::XUngrabServer(display);
}

/// A window's children, bottom to top.
unsafe fn children(display: *mut xlib::Display, window: xlib::Window) -> Vec<xlib::Window> {
    let (mut root, mut parent, mut count) = (0, 0, 0);
    let mut list: *mut xlib::Window = std::ptr::null_mut();
    if xlib::XQueryTree(display, window, &mut root, &mut parent, &mut list, &mut count) == 0 || list.is_null() {
        return Vec::new();
    }
    let found = std::slice::from_raw_parts(list, count as usize).to_vec();
    xlib::XFree(list.cast());
    found
}

/// Gives the app the keyboard, from wherever it is.
///
/// Through GTK's focus window, never the main window itself. X sends keys to
/// the window under the pointer when that one is inside the focused window,
/// and the page is inside the main window: typing in the address bar with the
/// pointer over the page went to the page (#2694).
pub(super) fn focus_app() {
    with_display(|h| unsafe {
        let target = gtk_focus_window(h).unwrap_or(h.window);
        xlib::XSetInputFocus(h.display, target, xlib::RevertToParent, xlib::CurrentTime);
    });
}

/// The window GTK takes its keys through: a 1x1 child it keeps just outside
/// the main window's corner. GDK has no call that names it.
unsafe fn gtk_focus_window(h: &Host) -> Option<xlib::Window> {
    children(h.display, h.window).into_iter().find(|&w| {
        let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
        xlib::XGetWindowAttributes(h.display, w, &mut attrs) != 0
            && (attrs.x, attrs.y, attrs.width, attrs.height) == (-1, -1, 1, 1)
            && attrs.map_state == xlib::IsViewable
    })
}

/// Ties a page's question to the main window and centres it on the page, once
/// CEF has opened it. CEF gives that window no owner, so the window manager
/// takes it for another app's: a click on Dray raised Dray over it, and a page
/// waiting on "Leave site?" hung with nothing to answer. Nothing reports the
/// window, so it is looked for, and for as long as another question is open:
/// Chromium asks one at a time, whichever tab each came from.
pub(super) fn own_question() {
    let mut tries = 100;
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let (owned, waiting) = with_display(|h| unsafe {
            let (open, new): (Vec<_>, Vec<_>) =
                questions(h.display).into_iter().partition(|&w| is_owned(h.display, w));
            if let Some(&question) = new.first() {
                xlib::XSetTransientForHint(h.display, question, h.window);
                center(h, question);
            }
            (!new.is_empty(), !open.is_empty())
        })
        .unwrap_or_default();
        tries = if waiting { 100 } else { tries - 1 };
        if owned || tries == 0 {
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

/// Puts a question over the page, where it was last drawn: typing in the
/// address bar stows the frame. Some window managers place an unowned window
/// wherever there is room.
unsafe fn center(h: &Host, question: xlib::Window) {
    let (Some((x, y, width, height)), Some((_, _, w, hgt))) = (rect(h.display, h.window), rect(h.display, question))
    else {
        return;
    };
    let page = PAGE.lock().unwrap().unwrap_or((0, 0, width, height));
    xlib::XMoveWindow(h.display, question, x + page.0 + (page.2 - w) / 2, y + page.1 + (page.3 - hgt) / 2);
}

/// A window's place on the screen and its size, in X pixels.
unsafe fn rect(display: *mut xlib::Display, window: xlib::Window) -> Option<(i32, i32, i32, i32)> {
    let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
    if xlib::XGetWindowAttributes(display, window, &mut attrs) == 0 {
        return None;
    }
    let (mut x, mut y, mut child) = (0, 0, 0);
    xlib::XTranslateCoordinates(display, window, attrs.root, 0, 0, &mut x, &mut y, &mut child);
    Some((x, y, attrs.width, attrs.height))
}

/// The questions on screen: windows of this process with no class, which the
/// main window and DevTools both have.
unsafe fn questions(display: *mut xlib::Display) -> Vec<xlib::Window> {
    let mut windows = longs(display, xlib::XDefaultRootWindow(display), c"_NET_CLIENT_LIST");
    windows.retain(|&w| {
        longs(display, w, c"_NET_WM_PID").first() == Some(&(std::process::id() as c_ulong)) && !has_class(display, w)
    });
    windows
}

unsafe fn is_owned(display: *mut xlib::Display, window: xlib::Window) -> bool {
    let mut owner = 0;
    xlib::XGetTransientForHint(display, window, &mut owner) != 0
}

unsafe fn has_class(display: *mut xlib::Display, window: xlib::Window) -> bool {
    let mut class: xlib::XClassHint = std::mem::zeroed();
    let found = xlib::XGetClassHint(display, window, &mut class) != 0;
    for name in [class.res_name, class.res_class] {
        if !name.is_null() {
            xlib::XFree(name.cast());
        }
    }
    found
}

/// A window's 32-bit property, empty where it has none.
unsafe fn longs(display: *mut xlib::Display, window: xlib::Window, name: &CStr) -> Vec<c_ulong> {
    let atom = xlib::XInternAtom(display, name.as_ptr(), xlib::False);
    let (mut kind, mut format, mut count, mut left) = (0, 0, 0, 0);
    let mut data: *mut c_uchar = std::ptr::null_mut();
    let read = xlib::XGetWindowProperty(
        display,
        window,
        atom,
        0,
        4096,
        xlib::False,
        xlib::AnyPropertyType as c_ulong,
        &mut kind,
        &mut format,
        &mut count,
        &mut left,
        &mut data,
    );
    if read != xlib::Success as c_int || data.is_null() {
        return Vec::new();
    }
    // Xlib hands 32-bit items over as C longs, 64 bits here.
    let out = if format == 32 { std::slice::from_raw_parts(data.cast(), count as usize).to_vec() } else { Vec::new() };
    xlib::XFree(data.cast());
    out
}
