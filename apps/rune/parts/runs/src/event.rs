use rune::{El, col, el, row, text};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::turns::{Event, Item, Transcript, tools};
use ui_base::{App, Place, Value, fade, kit, radius, shell::COLUMN, type_};
use ui_markdown::{Markdown, Paths};

/// One event as the chat draws it on its own (`EventRow.tsx`). The parts that
/// own the chat's rows draw it; what none of them takes yet is drawn plainly.
pub fn draw(app: &App, session: &str, transcript: &Transcript, event: &Event) -> El {
    app.draw(Place::Work(session, transcript, &Item::Event(event.clone())))
        .unwrap_or_else(|| plain(app, session, event))
}

/// The call that spawned a run, open on the brief it carries.
pub fn spawn(app: &App, session: &str, transcript: &Transcript, event: &Event) -> El {
    app.draw(Place::OpenCall(session, transcript, event))
        .unwrap_or_else(|| {
            let brief = input(event).and_then(|i| i["prompt"].as_str()).unwrap_or_default();
            let box_ = el()
                .w_full()
                .px(8.0)
                .py(8.0)
                .radius(radius::SM)
                .fill(fade(app.look().c.muted, 0.5))
                .child(said(app, brief, type_::CODE));
            col().w_full().gap(4.0).child(plain(app, session, event)).child(box_)
        })
}

/// What a call was given, or `None` for any other event.
pub fn input(event: &Event) -> Option<&Value> {
    match &event.payload {
        P::ToolCallStarted { input, .. } => Some(input),
        _ => None,
    }
}

fn plain(app: &App, session: &str, event: &Event) -> El {
    let look = app.look();
    let c = &look.c;
    match &event.payload {
        P::UserMessage { text, .. } => {
            let ink = look.bubble("color").unwrap_or(c.foreground);
            let bubble = kit::shadows(col(), look.shadow("--shadow-card"))
                .max_w(COLUMN * 0.85)
                .px(12.0)
                .py(8.0)
                .radius(radius::XL)
                .fill(look.bubble("background").unwrap_or(c.card))
                .child(said(app, text, type_::CHAT).color(ink));
            row().w_full().justify_end().child(bubble)
        }
        P::AssistantText { text, .. } => Markdown::new(event.id.clone(), text.clone())
            .paths(Paths::Found)
            .session(app, session)
            .joined()
            .render(app),
        P::Reasoning { .. } => quiet(app, "Thought".into()),
        P::ToolCallStarted {
            name,
            tool_type,
            input,
            title,
            ..
        } => {
            let of = title.clone().or_else(|| tools::summary(name, *tool_type, input));
            let verb = tools::label(tools::verb_name(name, *tool_type, input).as_str(), false);
            quiet(app, format!("{verb} {}", of.unwrap_or_default()))
        }
        P::Error { message, .. } => said(app, message, type_::CHAT).color(c.destructive),
        _ => app.draw(Place::Row(&event.session_id, event)).unwrap_or_else(el),
    }
}

fn said(app: &App, words: &str, font: rune::TextStyle) -> El {
    text(words.to_string())
        .font(font)
        .color(app.look().c.foreground)
        .wrap_anywhere()
        .shrink()
        .selectable(true)
}

fn quiet(app: &App, words: String) -> El {
    text(words)
        .font(type_::CHAT)
        .color(app.look().c.muted_foreground)
        .truncate()
}
