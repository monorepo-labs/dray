//! What does the reader want (`QuestionRequest.tsx`, `questionnaire.tsx`)?
//! No allow or deny: the answers are the reply.

use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, icon, row, text, text_input};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, Question, QuestionOption};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::store::request_of;
use ui_base::{App, Page, View, fade, radius, type_};

use crate::form::{Answer, Form, Spot, Step};
use crate::permission::{flowed, sideways};
use crate::{State, keys, own, respond};

/// The key of every form, so the window's own keys can tell the caret is in one.
pub const FORM: &str = ui_base::QUESTION_FORM;

/// `text-sm leading-snug`.
const LABEL: TextStyle = TextStyle {
    line_height: type_::line(14.0 * 1.375),
    ..TextStyle::new(14.0, 400.0)
};
const TITLE: TextStyle = TextStyle {
    line_height: type_::line(15.0 * 1.375),
    ..type_::medium(type_::CHAT)
};
/// The box for an answer of one's own, from one line to where it scrolls.
const BOX: (f32, f32) = (40.0, 160.0);

fn spot_key(request: &str, at: usize, spot: Spot) -> String {
    match spot {
        Spot::Choice(i) => format!("{request}:{at}:choice-{i}"),
        Spot::Text => format!("{request}:{at}:text"),
        Spot::Item => format!("{request}:{at}:item"),
    }
}

/// The open card's questions. None once it is closed, however long it is drawn.
fn asked(app: &App, request: &str) -> Option<(String, Vec<Question>)> {
    let ask = app.store.asks.iter().find(|a| request_of(a) == Some(request))?;
    match &ask.payload {
        P::QuestionsAsked { questions, .. } => Some((ask.session_id.clone(), questions.clone())),
        _ => None,
    }
}

/// The form behind `request`, begun by whatever touches it first.
fn form_of<'a>(app: &'a mut App, request: &str, questions: &[Question]) -> &'a mut Form {
    let forms = &mut app.part_mut::<State>().forms;
    forms.entry(request.into()).or_insert_with(|| Form::new(questions))
}

/// Runs `f` on the form behind `request`, then goes where it says. `ring` where
/// the keyboard did it.
fn on_form(
    app: &mut App,
    request: &str,
    ring: bool,
    tx: &mut Tx,
    f: impl FnOnce(&mut Form, &[Question]) -> Option<Step>,
) {
    let Some((session, questions)) = asked(app, request) else {
        return;
    };
    let form = form_of(app, request, &questions);
    let was = form.at;
    let step = f(form, &questions);
    if form.at != was {
        form.blur();
    }
    match step {
        None => {}
        Some(Step::Focus(spot)) => tx.focus(spot_key(request, form.at, spot), ring),
        Some(Step::Send) => {
            let answers = form.answers(&questions);
            respond(app, &session, request, "answer_questions", ("answers", answers.into()));
        }
    }
}

/// A key pressed where nothing wanted it, put to the card as if its pick had
/// the keyboard.
pub fn hand_in(app: &mut App, ask: &AgentEvent, questions: &[Question], key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(request) = request_of(ask) else { return false };
    let form = app.part::<State>().and_then(|s| s.forms.get(request));
    let at = form.map_or(0, |f| f.at);
    let choice = form.and_then(|f| f.answers.get(at)?.picked.first().copied());
    if questions.get(at).is_none_or(|q| q.options.is_empty()) {
        return false;
    }
    let spot = Spot::Choice(choice.unwrap_or(0));
    tx.focus(spot_key(request, at, spot), true);
    press(app, request, Some(spot), key, tx);
    true
}

/// A key with the caret in the form: on `spot`, or on one of its buttons.
fn press(app: &mut App, request: &str, spot: Option<Spot>, key: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = key.mods;
    let enter = key.key == Key::Enter;
    // Held down, only the arrows that walk a list go on.
    let held = tx.key_repeat();
    if enter && (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift {
        if held {
            return true;
        }
        on_form(app, request, true, tx, |form, all| Some(form.forward(all)));
        return true;
    }
    if mods.cmd || mods.ctrl || mods.alt {
        return false;
    }
    let digit = keys::digit(key);
    // The box keeps what it is typed, and its arrows; Shift with Return is its newline.
    if spot == Some(Spot::Text) {
        if enter && !mods.shift && !held {
            on_form(app, request, true, tx, |form, all| {
                form.answered_at(Spot::Text).then(|| form.forward(all))
            });
        }
        return enter && !mods.shift;
    }
    let on = |spot: Option<Spot>| spot.map(Step::Focus);
    if held && (digit.is_some() || matches!(key.key, Key::Left | Key::Right)) {
        return true;
    }
    match key.key {
        Key::Up | Key::Down => {
            let Some(spot) = spot else { return false };
            let down = key.key == Key::Down;
            on_form(app, request, true, tx, |form, all| {
                on(form.arrow(&all[form.at], spot, down))
            });
        }
        Key::Left | Key::Right => {
            let right = key.key == Key::Right;
            on_form(app, request, true, tx, |form, all| match spot {
                Some(Spot::Choice(i)) if !all[form.at].multi_select => on(form.sideways(&all[form.at], i, right)),
                _ if right => form.onward(),
                _ => form.back(),
            });
        }
        Key::Enter => {
            let Some(spot @ Spot::Choice(_)) = spot else {
                return false;
            };
            if !held {
                on_form(app, request, true, tx, |form, all| {
                    form.answered_at(spot).then(|| form.forward(all))
                });
            }
        }
        _ => {
            let Some(digit) = digit else { return false };
            on_form(app, request, true, tx, |form, all| {
                let asked = &all[form.at];
                asked.options.get(digit)?;
                form.click(asked, digit);
                on(Some(Spot::Choice(digit)))
            });
        }
    }
    true
}

pub fn draw(app: &App, ask: &AgentEvent, request: &str, questions: &[Question], beside: bool) -> Option<El> {
    let look = app.look();
    let state = app.part::<State>()?;
    let blank = Form::new(questions);
    let form = state.forms.get(request).unwrap_or(&blank);
    let (at, all) = (form.at, questions.len());
    let (asked, answer) = (questions.get(at)?, form.answers.get(at)?);
    let progress = (all > 1).then(|| {
        text(format!("Question {} of {all}", at + 1))
            .key("progress")
            .role("status")
            .font(TextStyle {
                features: "'tnum' 1",
                ..type_::medium(type_::XS)
            })
            .color(look.c.muted_foreground)
    });
    let on = request.to_string();
    let body = col()
        .key(FORM)
        .w_full()
        .gap(12.0)
        .children(progress)
        .child(item(app, request, at, asked, answer))
        .child(actions(look, request, form, state.sent.contains(request)))
        .on_key_preview(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let spot = tx.focused().and_then(|focused| spot_of(app, &on, focused));
            press(app, &on, spot, key, tx)
        });
    let reach = keys::reach(app, request);
    let mut card = col()
        .key(format!("ask:{request}"))
        .w_full()
        .max_w(448.0)
        .radius(radius::XL)
        .child(body);
    if reach.owns && reach.contested {
        card = card.outline(2.0, 8.0, fade(look.c.ring, 0.5));
    }
    // The agent waits on this, so it takes the caret: or what is typed next goes
    // into a prompt behind it. Once, never from beside the chat or a pane without
    // the focus, and not while the chat is kept behind another view, where it
    // would be spent unseen.
    let unseen = app.nav.page != Page::Task || app.nav.view != View::Chat;
    if unseen || beside || !own(app, ask) || state.focused.contains(request) {
        return Some(card);
    }
    let (of, first) = (request.to_string(), spot_key(request, at, Form::first(asked)));
    // On its own mount, since a pane's card is up before the pane has the focus.
    let taker = el().key("caret").on_mount(move |app: &mut App, tx: &mut Tx| {
        // The press that gave the pane the focus may have gone to one of its answers.
        let inside = tx.focused().is_some_and(|on| spot_of(app, &of, on).is_some());
        if app.part_mut::<State>().focused.insert(of.clone()) && !inside {
            tx.focus(first.clone(), true);
        }
    });
    Some(card.child(taker))
}

/// Which part of the question on screen is keyed `focused`.
fn spot_of(app: &App, request: &str, focused: &str) -> Option<Spot> {
    let at = app.part::<State>()?.forms.get(request).map_or(0, |f| f.at);
    let name = focused.strip_prefix(&format!("{request}:{at}:"))?;
    match name {
        "text" => Some(Spot::Text),
        "item" => Some(Spot::Item),
        name => name.strip_prefix("choice-")?.parse().ok().map(Spot::Choice),
    }
}

/// One question: its words, its choices and the box.
fn item(app: &App, request: &str, at: usize, asked: &Question, answer: &Answer) -> El {
    let look = app.look();
    let title = text(asked.question.clone())
        .key("title")
        .font(TITLE)
        .color(look.c.foreground)
        .wrap_anywhere()
        .mb(16.0);
    let choices = asked.options.iter().enumerate();
    let choices = choices.map(|(i, option)| choice(app, request, at, i, option, asked.multi_select, answer));
    let mut list = col()
        .key("choices")
        .role(if asked.multi_select { "group" } else { "radiogroup" })
        .label(asked.question.clone())
        .w_full()
        .gap(8.0)
        .children(choices);
    if !asked.multi_select {
        // Tab stops at a radio group once.
        list = list.focus_group();
    }
    let field = asked.free_text.then(|| field(look, request, at, answer));
    col()
        .key(spot_key(request, at, Spot::Item))
        .w_full()
        // A step leaves the keyboard here, but Tab goes past it.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .child(title)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .children((!asked.options.is_empty()).then_some(list))
                .children(field),
        )
}

fn choice(
    app: &App,
    request: &str,
    at: usize,
    i: usize,
    option: &QuestionOption,
    multiple: bool,
    answer: &Answer,
) -> El {
    let look = app.look();
    let c = &look.c;
    let on = answer.picked.contains(&i);
    let quiet = if look.dark {
        fade(c.input, 0.2)
    } else {
        rune::Color::TRANSPARENT
    };
    let over = if look.dark {
        fade(c.muted, 0.5)
    } else {
        look.var_or("--fill-soft", fade(c.muted, 0.5))
    };
    let edge = match (answer.missing(), on) {
        (true, _) => c.destructive,
        (_, true) => fade(c.primary, 0.4),
        _ => c.input,
    };
    let described = option.description.as_ref().filter(|d| !d.is_empty());
    // What sits beside the first line is centred on it.
    let nudge = if described.is_some() { 2.0 } else { 1.8 };
    let words = |s: &str, font, ink| text(flowed(s)).font(font).color(ink).wrap_anywhere();
    let preview = option.preview.as_ref().filter(|p| !p.is_empty()).map(|preview| {
        let frame = col()
            .w_full()
            .mt(6.0)
            .radius(radius::MD)
            .border(1.0, c.border)
            .clip_rounded(radius::MD);
        let words = text(preview.clone()).font(type_::XS.mono()).color(c.foreground);
        sideways(app, &format!("{request}:{at}:{i}"), frame, words, 11.0, 9.0)
    });
    let label = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(words(&option.label, type_::medium(LABEL), c.foreground))
        .children(described.map(|d| words(d, LABEL, c.muted_foreground)))
        .children(preview);
    let badge = el().size(20.0, 20.0).children((i < 9).then(|| {
        let font = TextStyle {
            line_height: 10.0,
            ..TextStyle::new(10.0, 500.0).mono()
        };
        row()
            .size(20.0, 20.0)
            .offset(0.0, 2.0 + nudge)
            .center()
            .radius(radius::MD)
            .border(1.0, c.input)
            .fill(c.background)
            .a11y_hidden()
            .child(text((i + 1).to_string()).font(font).color(c.muted_foreground))
    }));
    let of = request.to_string();
    let e = row()
        .key(spot_key(request, at, Spot::Choice(i)))
        .role(if multiple { "checkbox" } else { "radio" })
        .label(option.label.clone())
        .checked(on)
        .w_full()
        .items_start()
        .gap(10.0)
        .px(13.0)
        .py(9.0)
        .radius(radius::LG)
        .border(1.0, edge)
        .focus_border(c.ring)
        .focus_ring(3.0, 0.0, fade(c.ring, 0.5))
        .cursor(Cursor::Pointer)
        .child(mark(look, on, multiple).offset(0.0, nudge))
        .child(label)
        .child(badge)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            on_form(app, &of, false, tx, |form, all| {
                form.click(&all[form.at], i);
                None
            });
        });
    let e = if multiple {
        e
    } else {
        e.focus_selected(on || (answer.picked.is_empty() && i == 0))
    };
    if on {
        e.fill(c.muted)
    } else {
        e.fill(quiet).hover_fill(over)
    }
}

/// The radio's dot or the checkbox's tick.
fn mark(look: &Look, on: bool, multiple: bool) -> El {
    let c = &look.c;
    let corner = if multiple { 4.0 } else { 8.0 };
    let e = row().size(16.0, 16.0).shrink_by(0.0).center().radius(corner);
    if !on {
        let e = e.border(1.0, c.input);
        return if look.dark { e.fill(fade(c.input, 0.3)) } else { e };
    }
    e.fill(c.primary).child(if multiple {
        icon(&lucide::CHECK, 14.0).color(c.primary_foreground)
    } else {
        el().size(8.0, 8.0).radius(4.0).fill(c.primary_foreground)
    })
}

/// Prose can run to a sentence or two, so the box grows down before it scrolls.
fn field(look: &Look, request: &str, at: usize, answer: &Answer) -> El {
    let c = &look.c;
    let (of, typed) = (request.to_string(), request.to_string());
    let hint = "Something else…";
    let words = text_input(&answer.text, type_::SM)
        .key(spot_key(request, at, Spot::Text))
        .wrap_anywhere()
        .w_full()
        .min_h(BOX.0)
        .px(11.0)
        .py(9.0)
        .color(c.foreground)
        .placeholder(hint, c.muted_foreground)
        .label("Another answer")
        .no_focus_ring()
        .on_edit_opt(move |app: &mut App| {
            let (_, questions) = asked(app, &of)?;
            Some(&mut form_of(app, &of, &questions).answers.get_mut(at)?.text)
        })
        .on_input_change(move |app: &mut App, tx: &mut Tx| {
            on_form(app, &typed, false, tx, |form, all| {
                form.wrote(&all[form.at]);
                None
            });
        });
    let missing = answer.missing();
    let (red, glow) = if look.dark { (0.5, 0.4) } else { (1.0, 0.2) };
    let edge = match (missing, answer.text.focused) {
        (true, _) => fade(c.destructive, red),
        (_, true) => c.ring,
        _ => c.input,
    };
    let scroller = col()
        .key("answer")
        .w_full()
        .min_h(BOX.0)
        .max_h(BOX.1)
        .radius(radius::LG)
        .border(1.0, edge)
        .scroll(ScrollSpec::default())
        .child(words);
    let scroller = if look.dark {
        scroller.fill(fade(c.input, 0.3))
    } else {
        scroller
    };
    let scroller = if missing {
        scroller.outline(3.0, 0.0, fade(c.destructive, glow))
    } else {
        scroller.focus_within_ring(3.0, 0.0, fade(c.ring, 0.5))
    };
    // A textarea sits on a line of text, whose descent shows under it.
    col().w_full().pb(7.0).child(scroller)
}

type Move = fn(&mut Form, &[Question]) -> Option<Step>;

fn actions(look: &Look, request: &str, form: &Form, sent: bool) -> El {
    let button = |key: &str, label: &str, variant, go: Move| {
        let of = request.to_string();
        Button::new(key)
            .label(label)
            .size(Size::Sm)
            .variant(variant)
            .disabled(sent)
            .build(look)
            .h(32.0)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let ring = tx.focus_visible();
                on_form(app, &of, ring, tx, go);
            })
    };
    // CSS shares out what is left of the row past each one's padding.
    let share = |e: El, parts: f32| e.grow(parts).flex_basis(22.0);
    let next = if form.last() { "Send" } else { "Next" };
    row()
        .key("actions")
        .w_full()
        .gap(8.0)
        .items_center()
        .children((form.at > 0).then(|| button("previous", "Previous", Variant::Outline, |form, _| form.back())))
        .child(share(
            button("skip", "Skip", Variant::Outline, |form, all| Some(form.skip(all))),
            1.0,
        ))
        .child(share(
            button("next", next, Variant::Default, |form, all| Some(form.forward(all))),
            4.0,
        ))
}
