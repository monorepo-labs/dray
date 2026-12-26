//! The cards at the window's top left (`NoticeStack.tsx`).

use rune::{Beat, Color, Easing, El, Sequence, Transition, Tx, col, el, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, SHADOW_LG, Size, Tip, Variant, alert, shadows};
use ui_base::store::one_line;
use ui_base::{App, Notice, NoticeKind, Shortcut, fade, hint, radius, shell, type_};

use crate::stack::{Card, Stack, key};
use crate::{delete, hover, skip, take};

/// `max-w-64`, on each line of text.
const TEXT_MAX: f32 = 256.0;

/// A border, which in CSS takes room and in Rune does not.
pub const EDGE: f32 = 1.0;

/// `animate-in fade-in slide-in-from-top-2`, at tw-animate's own 150ms.
const IN: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -8.0),
    Beat::new(0.15).easing(Easing::EASE),
];

/// `slide-in-from-bottom-2`, for a card at the window's foot.
pub const IN_FROM_BELOW: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 8.0),
    Beat::new(0.15).easing(Easing::EASE),
];

/// What the button promises: what the reader will do there.
const fn action(kind: NoticeKind) -> &'static str {
    match kind {
        NoticeKind::Completed | NoticeKind::WorktreeFailed | NoticeKind::DraftSaved => "View",
        NoticeKind::Asking => "Answer",
        NoticeKind::Worktree => "Delete",
        NoticeKind::Pr => "Review",
        NoticeKind::IssueFailed => "Dismiss",
    }
}

fn bar_colour(look: &Look, kind: NoticeKind) -> Color {
    let c = &look.c;
    match kind {
        NoticeKind::Completed | NoticeKind::Pr => fade(c.accent_add, 0.7),
        NoticeKind::Asking => fade(c.accent_command, 0.7),
        NoticeKind::Worktree | NoticeKind::WorktreeFailed | NoticeKind::IssueFailed => fade(c.destructive, 0.7),
        NoticeKind::DraftSaved => fade(c.muted_foreground, 0.4),
    }
}

/// `shadow-lg ring-1 ring-foreground/10`, on both this stack and the sandboxes'.
pub fn lifted(look: &Look, card: El) -> El {
    let ring = rune::Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: fade(look.c.foreground, 0.1),
        inset: false,
    };
    shadows(card, SHADOW_LG).box_shadow(ring)
}

/// How a card arrives. Leaving, React takes it off the page at once.
/// A snapshot's is there already, as its clock stands still.
pub fn entering(app: &App, card: El, beats: &'static [Beat]) -> El {
    let card = card.transition(Transition::none());
    match app.handle() {
        Some(_) => card.sequence(Sequence::new(beats)).animated_changes(),
        None => card,
    }
}

/// A card's bottom bar, cut to its corners. Only the bar is: a clip on the
/// card itself would take its shadow off too.
pub fn drained(bar: El) -> El {
    let bar = bar.h(2.0).w_full().origin(0.0, 0.5).a11y_hidden();
    el().clip_rounded(radius::LG - EDGE)
        .child(bar.pin(Some(0.0), None, Some(0.0), Some(0.0)))
        .pin(Some(EDGE), Some(EDGE), Some(EDGE), Some(EDGE))
        .inert()
}

/// Every card up, oldest on top. `None` with none.
pub fn stack(app: &App, stack: &Stack) -> Option<El> {
    if stack.cards().is_empty() {
        return None;
    }
    let next = stack.next().map(key);
    let cards = stack.cards().iter().map(|c| {
        let of = key(&c.notice);
        card(app, c, next.as_ref() == Some(&of), stack.acted(&of))
    });
    let column = col().key("notices").items_start().gap(8.0).children(cards);
    // The cards under one that goes move up at once, as a web page lays out.
    Some(column.instant_changes().absolute(12.0, shell::TITLEBAR))
}

fn card(app: &App, card: &Card, is_next: bool, done: bool) -> El {
    let (look, notice) = (app.look(), &card.notice);
    let of = key(notice);
    let mut e = alert(look, row())
        .key(format!("notice/{}/{:?}/{}", of.0, of.1, card.arrivals))
        .gap(8.0)
        .pl(12.0 + EDGE)
        .pr(6.0 + EDGE)
        // Its own to press, or a click would reach the sidebar row underneath.
        .on_hover(|_: &mut App| {})
        .on_hover_change(move |app: &mut App, over, _| hover(app, &of, over));
    e = entering(app, lifted(look, e), IN);
    e = match &notice.detail {
        Some(detail) => e.items_start().py(10.0 + EDGE).child(two_lines(look, notice, detail)),
        None => e.items_center().py(6.0 + EDGE).child(title(look, &notice.label)),
    };
    let bar = el().fill(bar_colour(look, notice.kind)).live_w_frac(&card.clock.bar);
    e.child(buttons(app, notice, is_next, done)).child(drained(bar))
}

fn title(look: &Look, label: &str) -> El {
    text(label.to_string())
        .font(type_::medium(type_::UI))
        .color(look.var("--popover-foreground"))
}

/// The action, what it is about muted beside it, and the reason underneath.
fn two_lines(look: &Look, notice: &Notice, detail: &str) -> El {
    let ink = look.c.muted_foreground;
    let mut head = row().items_baseline().max_w(TEXT_MAX).gap(6.0);
    // Its label can be a whole sentence of a server's, where the others' never wrap.
    head = head.child(if notice.subject.is_some() {
        title(look, &notice.label)
    } else {
        title(look, &notice.label).wrap().shrink()
    });
    if let Some(subject) = notice.subject.as_ref().filter(|s| !s.is_empty()) {
        let subject = text(one_line(subject))
            .font(type_::UI)
            .color(ink)
            .truncate()
            .min_w(0.0)
            .shrink()
            .help(subject.clone());
        head = head.child(subject);
    }
    let mut lines = col().min_w(0.0).gap(2.0).pr(4.0).child(head);
    if !detail.is_empty() {
        lines = lines.child(
            text(detail.to_string())
                .font(type_::UI)
                .color(ink)
                .wrap()
                .max_w(TEXT_MAX),
        );
    }
    lines
}

fn buttons(app: &App, notice: &Notice, is_next: bool, done: bool) -> El {
    let look = app.look();
    let of = key(notice);
    let worktree = notice.kind == NoticeKind::Worktree;
    // Only the top card answers to the keys, so only it names them.
    let keyed = |e: El, shortcut| match is_next {
        true => {
            let key = format!("{}/{shortcut:?}", of.0);
            let tip = Tip::empty().keys(hint(app, &[shortcut])).side(rune::Side::Bottom);
            app.tip(&key, e.key(key.clone()), tip)
        }
        false => e,
    };

    let skip_it = (worktree && !done).then(|| {
        let of = of.clone();
        let button = Button::new("skip").label("Skip").variant(Variant::Ghost).muted();
        let button = button
            .size(Size::Xs)
            .build(look)
            .on_press(move |app: &mut App| skip(app, &of));
        keyed(button, Shortcut::NoticeTake)
    });

    let mut main = Button::new("take");
    main = if done {
        main.label("Deleted").icon(&lucide::CHECK).icon_size(14.0)
    } else {
        main.label(action(notice.kind))
    };
    if worktree {
        main = main.variant(Variant::Danger);
    }
    let main = main.size(Size::Xs).build(look);
    let notice = notice.clone();
    let main = if done {
        main.inert()
    } else if worktree {
        keyed(
            main.on_press(move |app: &mut App| delete(app, &notice.about)),
            Shortcut::NoticeDelete,
        )
    } else {
        keyed(
            main.on_press(move |app: &mut App, tx: &mut Tx| take(app, &notice, tx)),
            Shortcut::NoticeTake,
        )
    };
    row().items_center().gap(4.0).children(skip_it).child(main)
}
