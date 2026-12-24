//! Marks React draws inside the components ported here, so the icon script
//! never sees them.

use rune::Icon;

/// Lucide's folder, filled: at 14px the open shape reads as a shard.
pub static FOLDER: Icon = Icon::svg(
    "new-task-folder",
    r#"<svg viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#,
);

/// `MachineSelector.tsx`'s own, its light cut out of the lid.
pub static LAPTOP: Icon = Icon::svg(
    "new-task-laptop",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" d="M5 8h14a3 3 0 0 1 3 3v3a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3v-3a3 3 0 0 1 3-3Zm1 3.5a1 1 0 1 0 0 2a1 1 0 1 0 0-2Z"/><rect x="6" y="18.5" width="12" height="1.5" rx="0.75"/></svg>"#,
);

/// `ServerFilledIcon.tsx`, its lights cut out by the path: Rune draws no `<mask>`.
pub static SERVER: Icon = Icon::svg(
    "new-task-server",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" d="M3.5 2h17a2.5 2.5 0 0 1 2.5 2.5v3.5a2.5 2.5 0 0 1-2.5 2.5h-17A2.5 2.5 0 0 1 1 8v-3.5A2.5 2.5 0 0 1 3.5 2ZM6 4.75a1.5 1.5 0 1 0 0 3a1.5 1.5 0 1 0 0-3ZM3.5 12.5h17a2.5 2.5 0 0 1 2.5 2.5v3.5a2.5 2.5 0 0 1-2.5 2.5h-17A2.5 2.5 0 0 1 1 18.5v-3.5A2.5 2.5 0 0 1 3.5 12.5ZM6 15.25a1.5 1.5 0 1 0 0 3a1.5 1.5 0 1 0 0-3Z"/></svg>"#,
);

// `SandboxIcon.tsx`'s. Each is a shape and what is drawn on it in the card's
// colour, apart, since an icon here takes one ink.
pub static CUBE: Icon = Icon::svg(
    "new-task-cube",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 2 21 6.5v11L12 22l-9-4.5v-11z"/></svg>"#,
);
pub static CUBE_EDGES: Icon = Icon::svg(
    "new-task-cube-edges",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M3.5 7 12 11.3 20.5 7M12 11.3V21.5"/></svg>"#,
);
pub static TILE: Icon = Icon::svg(
    "new-task-tile",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><rect x="3" y="3" width="18" height="18" rx="5"/></svg>"#,
);
pub static TILE_PROMPT: Icon = Icon::svg(
    "new-task-tile-prompt",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m8 9 3 3-3 3M13 15h3"/></svg>"#,
);
pub static TILE_BRACKETS: Icon = Icon::svg(
    "new-task-tile-brackets",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8H8.5v8H10M14 8h1.5v8H14"/></svg>"#,
);
