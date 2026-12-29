//! The scene at play in a real window, on a page that stands in for the app's:
//! `DRAY_HOME=~/.dray-rune DRAY_HOLIDAY=moves cargo run -p part-holiday --example live-holiday`.

mod page;

use rune::El;
use ui_base::{App, Part, Place};

struct Frame;

impl Part for Frame {
    fn id(&self) -> &'static str {
        "frame"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Frame).then(|| page::page(app))
    }
}

fn main() {
    ui_base::run(&[&part_holiday::Holiday, &Frame]);
}
