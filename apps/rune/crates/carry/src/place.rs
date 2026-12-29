//! Where the window was, out of the file Tauri's window-state plugin keeps.

use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

/// What `desktop` keeps it under.
pub const KEY: &str = "window";
const FILE: &str = ".window-state.json";

#[derive(Deserialize)]
struct Kept {
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    #[serde(default)]
    prev_x: i32,
    #[serde(default)]
    prev_y: i32,
    #[serde(default)]
    maximized: bool,
    #[serde(default)]
    fullscreen: bool,
}

/// The frame of the app's one window, in physical pixels as this app keeps it.
/// The file never says at what scale, so neither does this.
pub fn read(config: &Path) -> Option<Value> {
    let bytes = std::fs::read(config.join(FILE)).ok()?;
    let windows: Value = serde_json::from_slice(&bytes).ok()?;
    let kept = Kept::deserialize(&windows["main"]).ok()?;
    if kept.width == 0 || kept.height == 0 {
        return None;
    }
    // Maximized, `x` and `y` are the maximized window's own.
    let (x, y) = if kept.maximized {
        (kept.prev_x, kept.prev_y)
    } else {
        (kept.x, kept.y)
    };
    Some(json!({
        "x": x,
        "y": y,
        "width": kept.width,
        "height": kept.height,
        "maximized": kept.maximized,
        "fullscreen": kept.fullscreen,
    }))
}
