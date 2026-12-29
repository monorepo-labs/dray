//! The Feed's own icons (`apps/desktop/frames/_feed6/glyphs.tsx`), filled as its
//! heart is.

use rune::Icon;

pub static REPLY: Icon = Icon::svg(
    "dray-reply-filled",
    r##"<svg viewBox="0 0 16 16"><path fill="currentColor" d="M6.32 2.68a.85.85 0 0 1 1.43.62v2.2c3.95.3 6.6 2.75 7 7.02.06.62-.72.93-1.1.44-1.45-1.85-3.25-2.62-5.9-2.68v2.42a.85.85 0 0 1-1.43.62L1.63 8.62a.85.85 0 0 1 0-1.24z"></path></svg>"##,
);

/// Heroicons' 16px solid `BookOpenIcon`.
pub static READ: Icon = Icon::svg(
    "heroicons-book-open-16",
    r##"<svg viewBox="0 0 16 16"><path fill="currentColor" d="M7.25 3.688a8.035 8.035 0 0 0-4.872-.523A.48.48 0 0 0 2 3.64v7.994c0 .345.342.588.679.512a6.02 6.02 0 0 1 4.571.81V3.688ZM8.75 12.956a6.02 6.02 0 0 1 4.571-.81c.337.075.679-.167.679-.512V3.64a.48.48 0 0 0-.378-.475 8.034 8.034 0 0 0-4.872.523v9.268Z"></path></svg>"##,
);

/// Lucide's heart, filled.
pub static HEART: Icon = Icon::svg(
    "lucide-heart-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"></path></svg>"##,
);
