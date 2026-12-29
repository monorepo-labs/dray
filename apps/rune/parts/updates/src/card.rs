//! The release a reader just updated to, waiting in the corner until they
//! dismiss it or open the changelog (`WhatsNewCard.tsx`).

use rune::{El, Side, col, el, icon, row, text};
use ui_base::icons::hero;
use ui_base::kit::{At, Button, Size, Variant, rail_pop, rail_trigger};
use ui_base::theme::fade;
use ui_base::{App, radius, type_};
use ui_updates::changelog::Release;

use crate::media;

/// How many items the card names before "+N more" takes over.
const SHOWN: usize = 3;
const WIDTH: f32 = 256.0;
/// The rail popover's menu id.
pub(crate) const RAIL: &str = "whats-new";
const TRIGGER: &str = "whats-new/rail";

/// The card, or `None` for a release with nothing in it.
pub fn view(app: &App, release: &Release) -> Option<El> {
    let look = app.look();
    let items: Vec<_> = release.sections.iter().flat_map(|s| &s.items).collect();
    if items.is_empty() {
        return None;
    }
    let picture = items.iter().find_map(|i| i.media.first()).map(|m| {
        let width = WIDTH - 12.0;
        let picture = media::view(app, m, width).radius(radius::SM).clip_rounded(radius::SM);
        row().px(6.0).pt(6.0).child(picture)
    });
    let bullet = |words: String| {
        let dot = el().size(5.0, 5.0).radius(2.5).fill(fade(look.c.muted_foreground, 0.6));
        // As tall as a line, so the dot stays on the first of two.
        let dot = row().h(type_::UI.line_height).items_center().child(dot);
        row().items_start().gap(8.0).child(dot).child(
            text(words)
                .font(type_::UI)
                .color(look.var("--popover-foreground"))
                .wrap()
                .max_lines(2)
                .min_w(0.0)
                .shrink(),
        )
    };
    let title = row()
        .items_center()
        .gap(6.0)
        .mb(4.0)
        .child(icon(&hero::SPARKLES, 14.0).color(look.c.accent_add))
        .child(
            text(heading(release))
                .font(type_::medium(type_::UI))
                .color(look.c.foreground),
        );
    let more = match items.len().saturating_sub(SHOWN) {
        0 => None,
        1 => Some("+1 more change".to_string()),
        n => Some(format!("+{n} more changes")),
    };
    let list = col()
        .gap(4.0)
        .children(items.iter().take(SHOWN).map(|i| bullet(i.heading())));
    let words = col()
        .gap(6.0)
        .px(12.0)
        .pt(10.0)
        .child(title)
        .child(list)
        .children(more.map(|m| text(m).font(type_::XS).color(look.c.muted_foreground)));
    let dismiss = Button::new("whats-new/dismiss")
        .label("Dismiss")
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .on_press(crate::close_whats_new);
    let view = Button::new("whats-new/view")
        .label("View all")
        .size(Size::Sm)
        .build(look)
        .on_press(crate::view_changelog);
    let card = col()
        .w(WIDTH)
        .role("region")
        .label("What's new")
        .children(picture)
        .child(words)
        .child(two_buttons(dismiss, view));
    Some(crate::surface(app, card))
}

fn heading(release: &Release) -> String {
    format!("What's new in Dray {}", release.version)
}

/// `grid grid-cols-2 gap-1.5 p-2.5`: a corner card's two answers.
pub(crate) fn two_buttons(no: El, yes: El) -> El {
    row()
        .equal_columns(2)
        .w_full()
        .gap(6.0)
        .padding(10.0)
        .children([no, yes])
}

/// In the icon rail the card waits behind a button that opens it to the side,
/// since pinned bottom left it would sit over the chat.
pub(crate) fn rail(app: &App, release: &Release) -> Option<El> {
    let look = app.look();
    let card = view(app, release)?;
    let open = app.menu(RAIL).is_some();
    let trigger = Button::new(TRIGGER)
        .name(heading(release))
        .icon(&hero::SPARKLES)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .rest_ink(look.c.accent_add)
        .ink(look.c.foreground)
        .menu_open(open)
        .build(look)
        .on_press(|app: &mut App| match app.menu(RAIL) {
            Some(_) => app.menu = None,
            None => app.open_menu(RAIL, At::Key(TRIGGER.into(), Side::Right)),
        });
    if open {
        app.float(|layer| rail_pop(layer, TRIGGER, card, |app: &mut App, _| app.menu = None));
    }
    let trigger = rail_trigger(trigger, &heading(release), open);
    Some(trigger)
}
