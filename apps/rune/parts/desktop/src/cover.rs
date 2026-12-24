//! Whether other windows cover this one whole, which X11 tells and Rune passes over
//! (`report_covered`, `lib/covered.ts`). On a Mac Rune hears it, and draws nothing then.

use std::error::Error;

use rune::raw_window_handle::RawWindowHandle;
use rune::{AppHandle, WindowHandle};
use ui_base::App;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt, EventMask, Visibility, Window};

/// Has the app rest while the window is covered, as while it is minimised. Wayland says nothing of it.
pub fn watch(window: &WindowHandle, app: AppHandle<App>) {
    let id = window.with_raw_handle(|handle| match handle.as_raw() {
        RawWindowHandle::Xlib(x) => u32::try_from(x.window).ok(),
        RawWindowHandle::Xcb(x) => Some(x.window.get()),
        _ => None,
    });
    let Ok(Some(id)) = id else { return };
    let heard = std::thread::Builder::new().name("cover".into()).spawn(move || {
        let ended = listen(id, |covered| {
            app.update_if(move |app, tx| {
                app.shown(!covered, tx);
                !covered
            })
        });
        if let Err(e) = ended {
            log::info!("not told when the window is covered: {e}");
        }
    });
    if let Err(e) = heard {
        log::warn!("could not listen for the window being covered: {e}");
    }
}

/// Tells `moved` each time that changes, until the window goes. On a connection of its
/// own: what is asked of a window is kept by connection, so Rune's hears what it did.
fn listen(window: Window, moved: impl Fn(bool)) -> Result<(), Box<dyn Error>> {
    let (x11, _) = x11rb::connect(None)?;
    let mask = EventMask::VISIBILITY_CHANGE | EventMask::STRUCTURE_NOTIFY;
    x11.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(mask))?
        .check()?;
    let mut was = false;
    loop {
        let covered = match x11.wait_for_event()? {
            Event::VisibilityNotify(e) => e.state == Visibility::FULLY_OBSCURED,
            Event::DestroyNotify(e) if e.window == window => return Ok(()),
            _ => continue,
        };
        if covered != was {
            moved(covered);
            was = covered;
        }
    }
}
