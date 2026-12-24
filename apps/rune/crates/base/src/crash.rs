//! What the window draws once drawing has failed (`CrashScreen.tsx`).

use rune::{El, PanicPhase, PanicReport, Tx, col, text};
use ui_kit::Button;

use crate::{App, type_};

/// A blank window says nothing, and the sessions run on in the server, so the
/// reader is told both and given a way back.
pub fn screen(app: &App) -> El {
    let look = app.look();
    let reload = Button::new("crash/reload")
        .label("Reload")
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| {
            app.reload();
            tx.recover_panic();
        });
    let said = text("Dray hit an error and stopped drawing. Your sessions are still running.")
        .font(type_::UI)
        .color(look.c.muted_foreground);
    col()
        .key("crash")
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(look.c.background)
        .child(said)
        .child(reload)
}

/// A handler that failed is reported and the window carries on, as a browser's
/// does. Only a view that cannot be drawn leaves nothing to carry on with.
pub(crate) fn caught(app: &mut App, report: &PanicReport, tx: &mut Tx) {
    log::error!("caught a panic: {}", report.details());
    let parts = app.parts();
    parts.iter().for_each(|p| p.crashed(report, app));
    // Rune asks for the changed state at every frame, so failing there twice is
    // failing for good, like a view.
    let stuck = report.phase() == PanicPhase::Poll && report.is_repeat();
    if report.phase() == PanicPhase::View || stuck {
        app.crashed = true;
    } else if !report.is_repeat() {
        tx.recover_panic();
    } else if let Some(handle) = app.handle() {
        // Rune will not recover twice in five seconds from here, but will from outside.
        handle.update(|_, tx| tx.recover_panic());
    }
}
