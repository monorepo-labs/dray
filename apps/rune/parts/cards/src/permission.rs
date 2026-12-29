//! May the agent run this (`PermissionRequest.tsx`)?

use rune::{Color, El, Shadow, TextStyle, Tx, col, row, text};
use ui_base::dray_core::analytics::FeedCount;
use ui_base::dray_core::events::{
    AgentEvent, AgentEventPayload as P, PermissionBehavior, PermissionOption, PermissionOptionKind as Kind,
};
use ui_base::dray_core::harness::Harness;
use ui_base::kit::{Button, Look, Size, Variant, shadows, truncated};
use ui_base::store::request_of;
use ui_base::theme::{SCROLL_BAR, ScrollBar};
use ui_base::turns::tools;
use ui_base::{Action, App, PanelTab, fade, radius, type_};

use crate::{State, keys, respond};

/// By how much each grants, so a fast click can't land on one that lasts.
fn sorted(options: &[PermissionOption]) -> Vec<&PermissionOption> {
    let mut all: Vec<_> = options.iter().collect();
    all.sort_by_key(|o| match o.kind {
        Kind::Once => 0,
        Kind::AlwaysRule => 1,
        Kind::AlwaysDirectory => 2,
        Kind::SwitchMode => 3,
        Kind::Deny => 4,
    });
    all
}

/// What Return presses: Allow once, until a number moves it.
fn picked<'a>(app: &'a App, request: &str, options: &'a [PermissionOption]) -> Option<&'a str> {
    let moved = app.part::<State>()?.picks.get(request).map(String::as_str);
    moved.or_else(|| Some(&options.iter().find(|o| o.kind == Kind::Once)?.id))
}

/// `lib/format.ts`'s `truncate`, which counts as JavaScript does.
fn cut(words: &str, max: usize) -> String {
    if words.encode_utf16().count() <= max {
        return words.into();
    }
    let mut units = 0;
    let kept = words.chars().take_while(|c| {
        units += c.len_utf16();
        units <= max
    });
    format!("{}…", kept.collect::<String>())
}

/// Words as HTML runs them, a new line being a space like any other.
pub fn flowed(words: &str) -> String {
    let space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}');
    let words: Vec<_> = words.split(space).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

/// A lone surface over the page, ringed only where another card is up too.
fn shell(look: &Look, reach: keys::Reach) -> El {
    let c = &look.c;
    let mut lift = look.shadow("--shadow-raised-card");
    if lift.is_empty() {
        lift = look.shadow("--shadow-card");
    }
    let card = shadows(col(), lift)
        .w_full()
        // Its border is inside the box here, and outside the padding in CSS.
        .padding(17.0)
        .radius(radius::XXL)
        .border(1.0, look.var_or("--card-edge", c.border))
        .fill(look.var_or("--permission-card", c.card));
    if reach.owns && reach.contested {
        card.outline(2.0, 0.0, fade(c.ring, 0.5))
    } else {
        card
    }
}

/// The command or the path, which nothing else on screen is sure to show.
fn argument(app: &App, request: &str, words: String) -> El {
    let c = &app.look().c;
    let frame = col()
        .w_full()
        .mb(12.0)
        .radius(radius::LG)
        .border(1.0, c.border)
        .clip_rounded(radius::LG);
    let words = text(words).font(type_::XS.mono()).color(c.foreground).selectable(true);
    sideways(app, request, frame, words, 13.0, 11.0)
}

/// Lines that never wrap, in a box that scrolls to their ends.
pub fn sideways(app: &App, id: &str, frame: El, words: El, px: f32, py: f32) -> El {
    let [line, room] = app
        .part::<State>()
        .and_then(|s| s.widths.get(id))
        .copied()
        .unwrap_or_default();
    // The bar is under the words while there is one, as in CSS, and not over them.
    let bar = if line > room { SCROLL_BAR } else { 0.0 };
    let measured = |of: usize| {
        let id = id.to_string();
        move |app: &mut App, [_, _, width, _]: [f32; 4], tx: &mut Tx| {
            let kept = &mut app.part_mut::<State>().widths.entry(id.clone()).or_default()[of];
            // Moved by a scroll, not resized.
            if std::mem::replace(kept, width) == width {
                tx.live_only();
            }
        }
    };
    let words = col().px(px).pt(py).pb(py + bar).on_layout_tx(measured(0)).child(words);
    let scroller = row()
        .key("argument")
        .w_full()
        .scroll_x()
        .child(words)
        .scroll_bar_styled(app.look().scroll_bar().horizontal());
    frame.on_layout_tx(measured(1)).child(scroller)
}

pub fn draw(app: &App, ask: &AgentEvent, request: &str, beside: bool) -> Option<El> {
    let P::PermissionRequested {
        tool_name,
        input,
        options,
        ..
    } = &ask.payload
    else {
        return None;
    };
    let look = app.look();
    let c = &look.c;
    let plan = (!beside).then(|| tools::plan_asked(tool_name, input)).flatten();
    let subject = subject(ask);
    let reach = keys::reach(app, request);
    let sent = app.part::<State>()?.sent.contains(request);

    let words = if plan.is_some() {
        ui_markdown::Markdown::new(format!("plan:{request}"), subject).render(app)
    } else {
        // That column is narrow, and with no description this is often the whole command.
        let subject = if beside { cut(subject, 140) } else { subject.to_string() };
        text(flowed(&subject))
            .font(rune::TextStyle {
                line_height: type_::line(type_::CHAT.size * 1.375),
                ..type_::CHAT
            })
            .color(c.foreground)
            .wrap_anywhere()
            .selectable(true)
    };
    let shown = tools::argument(input).filter(|a| plan.is_none() && !a.is_empty());
    let view_plan = plan.is_some().then(|| {
        Button::new("view-plan")
            .label("View plan")
            .size(Size::Sm)
            .variant(Variant::Outline)
            .build(look)
            .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::Panel(Some(PanelTab::Plan)), tx))
    });
    let picked = picked(app, request, options).filter(|_| reach.owns);
    let answers = sorted(options).into_iter().enumerate().map(|(i, option)| {
        let digit = (reach.owns && i < 9).then_some(i + 1);
        let button = answer(look, option, digit, sent, picked == Some(&option.id));
        presses(button, ask, request, option)
    });
    let answers = row()
        .w_full()
        .mt(12.0)
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .children(view_plan)
        .children(answers);
    let card = shell(look, reach)
        .key(format!("ask:{request}"))
        .children(shown.map(|a| argument(app, request, a)))
        .child(words)
        .child(answers);
    // An MCP server's confirm is a sentence and two buttons. On Claude Code it is
    // the one card with no input.
    let harness = app.store.session(&ask.session_id).map(|s| s.harness);
    Some(if !beside && harness == Some(Harness::ClaudeCode) && input.is_null() {
        card.max_w(384.0).self_start()
    } else {
        card
    })
}

/// What a card asks for, as its harness says it: a sentence, or a plan.
fn subject(ask: &AgentEvent) -> &str {
    let P::PermissionRequested {
        tool_name,
        display_name,
        title,
        description,
        ..
    } = &ask.payload
    else {
        return "";
    };
    let names = [description, title, display_name];
    names.into_iter().find_map(|n| n.as_deref()).unwrap_or(tool_name)
}

/// What a post asks to run, as a line of its own under what it is for.
pub fn post(app: &App, ask: &AgentEvent, request: &str) -> Option<El> {
    let P::PermissionRequested { tool_name, input, .. } = &ask.payload else {
        return None;
    };
    let c = &app.look().c;
    let subject = subject(ask);
    let e = col().key(format!("ask:{request}")).w_full().gap(10.0);
    if tools::plan_asked(tool_name, input).is_some() {
        let plan = ui_markdown::Markdown::new(format!("plan:{request}"), subject).font(type_::BASE);
        return Some(e.child(plan.render(app)));
    }
    let words = text(flowed(subject))
        .font(type_::BASE)
        .color(c.foreground)
        .wrap_anywhere()
        .selectable(true);
    let command = tools::argument(input).filter(|a| !a.is_empty()).map(|command| {
        let font = TextStyle {
            line_height: type_::line(20.0),
            ..type_::UI.mono()
        };
        let words = text(command).font(font).color(c.foreground).selectable(true);
        let frame = col()
            .key("command")
            .w_full()
            .radius(radius::LG)
            .fill(fade(c.muted, 0.5))
            .clip_rounded(radius::LG);
        sideways(app, request, frame, words, 15.0, 8.0)
    });
    Some(e.child(words).children(command))
}

/// A post's buttons, always one line: a rule carries its own command, so it is
/// what gives way.
pub fn answers(app: &App, ask: &AgentEvent, request: &str) -> Option<El> {
    let P::PermissionRequested { options, .. } = &ask.payload else {
        return None;
    };
    let look = app.look();
    let sent = app.part::<State>()?.sent.contains(request);
    let answers = sorted(options).into_iter().map(|option| {
        let (variant, ink) = paint(look, option);
        let gives = variant == Variant::Outline;
        let label = flowed(&option.label);
        let words = truncated(&label, 1)
            .font(type_::medium(type_::SM))
            .color(ink)
            .min_w(0.0)
            .shrink();
        let button = Button::new(format!("option:{}", option.id))
            .name(label)
            .leading(words)
            .size(Size::Post)
            .variant(variant)
            .disabled(sent)
            .build(look);
        let button = if gives {
            button.min_w(0.0).shrink()
        } else {
            button.shrink_by(0.0)
        };
        presses(button, ask, request, option)
    });
    Some(row().min_w(0.0).shrink().gap(6.0).items_center().children(answers))
}

/// `button`, which answers the card with `option`.
fn presses(button: El, ask: &AgentEvent, request: &str, option: &PermissionOption) -> El {
    let (session, request, option) = (ask.session_id.clone(), request.to_string(), option.clone());
    button.on_press(move |app: &mut App, tx: &mut Tx| allow(app, &session, &request, &option, tx))
}

fn allow(app: &mut App, session: &str, request: &str, option: &PermissionOption, tx: &mut Tx) {
    let what = ("optionId", option.id.as_str().into());
    let said = flowed(&option.label);
    let how = match option.behavior {
        PermissionBehavior::Deny => FeedCount::Denied,
        PermissionBehavior::Allow => FeedCount::Allowed,
    };
    respond(app, session, request, "respond_permission", what, said, how, tx);
}

fn paint(look: &Look, option: &PermissionOption) -> (Variant, Color) {
    match option.kind {
        Kind::Once => (Variant::Default, look.c.button_primary_foreground),
        Kind::Deny => (Variant::Destructive, look.c.destructive),
        // These outlast the call, so they read as a choice and not the obvious one.
        _ => (Variant::Outline, look.c.foreground),
    }
}

fn answer(look: &Look, option: &PermissionOption, digit: Option<usize>, sent: bool, picked: bool) -> El {
    let (variant, ink) = paint(look, option);
    let mut button = Button::new(format!("option:{}", option.id))
        .label(flowed(&option.label))
        .size(Size::Sm)
        .variant(variant)
        .disabled(sent)
        .wraps();
    if let Some(digit) = digit {
        let font = rune::TextStyle {
            line_height: 15.0,
            ..type_::medium(rune::TextStyle::new(10.0, 500.0)).mono()
        };
        let digit = text(digit.to_string()).font(font).color(fade(ink, 0.6));
        button = button.trailing(digit.a11y_hidden().ml(2.0));
    }
    let button = button.build(look);
    if !picked {
        return button;
    }
    let gap = Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: look.c.card,
        inset: false,
    };
    button.box_shadow(gap).outline(2.0, 1.0, fade(look.c.ring, 0.6))
}

/// A number moves the pick, and Return presses it.
pub fn key(app: &mut App, ask: &AgentEvent, digit: Option<usize>, tx: &mut Tx) -> bool {
    let (P::PermissionRequested { options, .. }, Some(request)) = (&ask.payload, request_of(ask)) else {
        return false;
    };
    let Some(digit) = digit else {
        let picked = picked(app, request, options);
        let Some(option) = options.iter().find(|o| picked == Some(o.id.as_str())) else {
            return false;
        };
        allow(app, &ask.session_id, request, option, tx);
        return true;
    };
    let Some(option) = sorted(options).get(digit).map(|o| o.id.clone()) else {
        return false;
    };
    app.part_mut::<State>().picks.insert(request.into(), option);
    true
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_cut_never_splits_an_emoji() {
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("abcd", 3), "abc…");
        assert_eq!(cut("ab😀d", 3), "ab…");
        assert_eq!(cut("ab😀d", 4), "ab😀…");
    }
}
