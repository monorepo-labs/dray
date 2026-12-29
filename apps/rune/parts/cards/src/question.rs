//! What does the reader want? No allow or deny: the answers are the reply. The
//! rows are the Feed's (`apps/desktop/frames/feed`), in a chat as in a post.

use rune::{
    Color, Cursor, El, Icon, Key, KeyEvent, ScrollSpec, Span, TextStyle, Transition, Tx, col, el, icon, row, text,
    text_input,
};
use ui_base::dray_core::analytics::FeedCount;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, Question, QuestionOption};
use ui_base::kit::{Button, Look, Size, TRANSITION, Variant, animate_in, kbd};
use ui_base::store::request_of;
use ui_base::{App, Page, View, fade, radius, type_};

use crate::form::{Answer, Form, Spot, Step};
use crate::permission::{flowed, sideways};
use crate::{State, keys, own, respond};

/// Lucide's check at `stroke-width: 3`.
static HEAVY_CHECK: Icon = Icon::svg(
    "lucide-check-heavy",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"></path></svg>"##,
);

/// The key of every form, so the window's own keys can tell the caret is in one.
pub const FORM: &str = ui_base::QUESTION_FORM;

/// An option's words, and what is typed beside them.
const WORDS: TextStyle = TextStyle {
    line_height: type_::line(20.0),
    ..TextStyle::new(14.0, 400.0)
};
/// Where an answer of one's own stops growing and scrolls.
const BOX: f32 = 160.0;

/// Where a card is drawn, which says how it looks and which keys are its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Chat,
    /// A child's, over its parent's composer.
    Beside,
    /// A post, one of many: no card has the caret or the number keys.
    Feed,
}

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
            let (answers, said) = (form.answers(&questions), form.said(&questions));
            let how = match answers.is_empty() {
                true => FeedCount::Skipped,
                false => FeedCount::Answered,
            };
            let what = ("answers", answers.into());
            respond(app, &session, request, "answer_questions", what, said, how, tx);
        }
    }
}

/// A key pressed where nothing wanted it, put to the card.
pub fn hand_in(app: &mut App, ask: &AgentEvent, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(request) = request_of(ask) else { return false };
    let at = app
        .part::<State>()
        .and_then(|s| s.forms.get(request))
        .map_or(0, |f| f.at);
    let took = press(app, request, Some(Spot::Item), At::Chat, key, tx);
    let still = app
        .part::<State>()
        .and_then(|s| s.forms.get(request))
        .is_some_and(|f| f.at == at);
    if took && still && tx.focused().is_none() {
        tx.focus(spot_key(request, at, Spot::Item), false);
    }
    took
}

/// A key with the caret in the form: on `spot`, or on one of its buttons.
fn press(app: &mut App, request: &str, spot: Option<Spot>, place: At, key: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = key.mods;
    let enter = key.key == Key::Enter;
    // Held down, only the arrows that walk a list go on.
    let held = tx.key_repeat();
    if enter && (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift {
        if !held {
            on_form(app, request, true, tx, Form::forward);
        }
        return true;
    }
    if mods.cmd || mods.ctrl || mods.alt {
        return false;
    }
    // The box keeps what it is typed, and its arrows; Shift with Return is its newline.
    if spot == Some(Spot::Text) {
        match key.key {
            Key::Enter if !mods.shift && !held => on_form(app, request, true, tx, |form, all| {
                form.answers[form.at].typed.then(|| form.forward(all))?
            }),
            Key::Escape if !app.tip_escaped(key, tx) => tx.blur(),
            Key::Escape => {}
            _ => return enter && !mods.shift,
        }
        return true;
    }
    match key.key {
        Key::Up | Key::Down => {
            let Some(spot) = spot else { return false };
            let down = key.key == Key::Down;
            on_form(app, request, true, tx, |form, all| {
                form.arrow(&all[form.at], spot, down).map(Step::Focus)
            });
            true
        }
        Key::Left | Key::Right => {
            let Some((_, all)) = asked(app, request).filter(|(_, all)| all.len() > 1) else {
                return false;
            };
            if !held {
                let go = if key.key == Key::Right {
                    Form::onward
                } else {
                    Form::back
                };
                form_of(app, request, &all);
                on_form(app, request, true, tx, go);
            }
            true
        }
        Key::Enter => match spot {
            Some(Spot::Choice(i)) => {
                if !held {
                    on_form(app, request, true, tx, |form, all| form.pick(all, i));
                }
                true
            }
            // On the card itself, it sends what is ticked.
            Some(Spot::Item) if place != At::Feed => {
                let form = app.part::<State>().and_then(|s| s.forms.get(request));
                let ticked = form.is_some_and(|f| f.answers[f.at].given());
                if ticked && !held {
                    on_form(app, request, true, tx, Form::forward);
                }
                ticked
            }
            _ => false,
        },
        _ => {
            let Some(digit) = keys::digit(key).filter(|_| place != At::Feed) else {
                return false;
            };
            let Some((_, all)) = asked(app, request) else {
                return false;
            };
            let at = form_of(app, request, &all).at;
            let last = all[at].options.len();
            if digit > last || digit == last && !all[at].free_text {
                return false;
            }
            if !held {
                on_form(app, request, false, tx, |form, all| match digit == last {
                    true => Some(Step::Focus(Spot::Text)),
                    false => form.pick(all, digit),
                });
            }
            true
        }
    }
}

/// The question on screen, its answers and its buttons, as `place` has them.
pub fn draw(app: &App, ask: &AgentEvent, request: &str, questions: &[Question], place: At) -> Option<El> {
    let look = app.look();
    let state = app.part::<State>()?;
    let blank = Form::new(questions);
    let form = state.forms.get(request).unwrap_or(&blank);
    let (at, all) = (form.at, questions.len());
    let (asked, answer) = (questions.get(at)?, form.answers.get(at)?);
    let sent = state.sent.contains(request);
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
        .gap(10.0)
        .children(progress)
        .child(item(app, request, at, asked, answer, place, sent))
        .child(actions(look, request, form, asked.multi_select, sent))
        .on_key_preview(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let spot = tx.focused().and_then(|focused| spot_of(app, &on, focused));
            press(app, &on, spot, place, key, tx)
        });
    if place == At::Feed {
        return Some(body.key(format!("ask:{request}")));
    }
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
    if unseen || place == At::Beside || !own(app, ask) || state.focused.contains(request) {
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
fn item(app: &App, request: &str, at: usize, asked: &Question, answer: &Answer, place: At, sent: bool) -> El {
    let look = app.look();
    let font = match place {
        At::Feed => type_::BASE,
        _ => type_::medium(type_::CHAT),
    };
    let title = text(asked.question.clone())
        .key("title")
        .font(font)
        .color(look.c.foreground)
        .wrap_anywhere();
    let rows = asked.options.iter().enumerate();
    let rows = rows.map(|(i, option)| choice(app, request, at, i, option, asked, answer, place).disabled(sent));
    let own = asked.free_text.then(|| field(look, request, at, asked, answer, place));
    let list = col()
        .key("choices")
        .role("group")
        .label(asked.question.clone())
        .w_full()
        .gap(6.0)
        .children(rows)
        .children(own);
    col()
        .key(spot_key(request, at, Spot::Item))
        .w_full()
        .gap(10.0)
        // A step leaves the keyboard here, but Tab goes past it.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .child(title)
        .child(list)
}

/// What a card holds to pick from, or to write in.
fn pick_row(look: &Look, on: bool) -> El {
    let c = &look.c;
    let e = row()
        .w_full()
        .items_start()
        .gap(10.0)
        .px(15.0)
        .py(8.0)
        .radius(radius::LG)
        .border(1.0, Color::TRANSPARENT);
    match on {
        true => e.fill(c.muted),
        false => e.fill(fade(c.muted, 0.5)).hover_fill(c.muted),
    }
    .hover_motion(TRANSITION, TRANSITION)
}

/// The number that does what a press does, at a row's end.
fn number(look: &Look, i: usize, place: At) -> Option<El> {
    let keyed = place != At::Feed && i < 9;
    let cap = || kbd(look, &(i + 1).to_string()).fill(fade(look.c.background, 0.6));
    keyed.then(|| cap().key("number").shrink_by(0.0).a11y_hidden())
}

#[expect(clippy::too_many_arguments, reason = "one row of one question")]
fn choice(
    app: &App,
    request: &str,
    at: usize,
    i: usize,
    option: &QuestionOption,
    asked: &Question,
    answer: &Answer,
    place: At,
) -> El {
    let look = app.look();
    let c = &look.c;
    let (on, multiple) = (answer.picked.contains(&i), asked.multi_select);
    let label = flowed(&option.label);
    let described = option.description.as_deref().map(flowed).filter(|d| !d.is_empty());
    // Two spaces are the design's 8px, and take the description down with them.
    let line = match &described {
        Some(more) => format!("{label}  {more}"),
        None => label.clone(),
    };
    let (named, whole) = (label.len(), line.len());
    let words = text(line)
        .font(WORDS)
        .color(c.foreground)
        .spans(vec![
            Span::new(0, named).weight(500.0),
            Span::new(named, whole).color(c.muted_foreground),
        ])
        .wrap_anywhere();
    let preview = option.preview.as_ref().filter(|p| !p.is_empty()).map(|preview| {
        let frame = col()
            .key("preview")
            .w_full()
            .mt(6.0)
            .radius(radius::MD)
            .border(1.0, c.border)
            .clip_rounded(radius::MD);
        let words = text(preview.clone()).font(type_::XS.mono()).color(c.foreground);
        sideways(app, &format!("{request}:{at}:{i}"), frame, words, 11.0, 9.0)
    });
    let of = request.to_string();
    let e = pick_row(look, on)
        .key(spot_key(request, at, Spot::Choice(i)))
        .role(if multiple { "checkbox" } else { "button" })
        .label(option.label.clone())
        .focusable(true)
        .focus_border(c.ring)
        .focus_ring(3.0, 0.0, fade(c.ring, 0.5))
        .cursor(Cursor::Pointer)
        .children(multiple.then(|| tick(look, on)))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(words)
                .children(preview),
        )
        .children(number(look, i, place))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let ring = tx.focus_visible();
            on_form(app, &of, ring, tx, |form, all| form.pick(all, i));
        });
    if multiple { e.checked(on) } else { e }
}

fn tick(look: &Look, on: bool) -> El {
    let c = &look.c;
    let e = row()
        .key("tick")
        .size(16.0, 16.0)
        .mt(2.0)
        .shrink_by(0.0)
        .center()
        .radius(5.0);
    match on {
        true => e
            .fill(c.primary)
            .child(icon(&HEAVY_CHECK, 12.0).color(c.primary_foreground)),
        false => e.border(1.0, fade(c.foreground, 0.25)),
    }
}

/// The last row, for an answer that is not on the list. It grows down with what
/// is written before it scrolls.
fn field(look: &Look, request: &str, at: usize, asked: &Question, answer: &Answer, place: At) -> El {
    let c = &look.c;
    let (of, typed) = (request.to_string(), request.to_string());
    let words = text_input(&answer.text, WORDS)
        .key(spot_key(request, at, Spot::Text))
        .wrap_anywhere()
        .w_full()
        .min_h(20.0)
        .color(c.foreground)
        .placeholder("Something else…", c.muted_foreground)
        .label("Another answer")
        .no_focus_ring()
        .on_edit_opt(move |app: &mut App| {
            let (_, questions) = self::asked(app, &of)?;
            Some(&mut form_of(app, &of, &questions).answers.get_mut(at)?.text)
        })
        .on_input_change(move |app: &mut App, tx: &mut Tx| {
            on_form(app, &typed, false, tx, |form, all| {
                form.wrote(&all[form.at]);
                None
            });
        });
    let scroller = col()
        .key("answer")
        .grow(1.0)
        .shrink()
        // With no width at all it can't take the caret as it comes up.
        .min_w(1.0)
        .max_h(BOX)
        .scroll(ScrollSpec::default())
        .child(words);
    let (send, focus) = (request.to_string(), spot_key(request, at, Spot::Text));
    let end = if answer.typed && !asked.multi_select {
        let button = Button::new("answer-own")
            .label("Answer")
            .size(Size::Xs)
            .build(look)
            .my(-2.0)
            .mr(-6.0)
            .shrink_by(0.0)
            .on_press(move |app: &mut App, tx: &mut Tx| on_form(app, &send, false, tx, Form::forward));
        Some(animate_in(button, Transition::opacity()))
    } else {
        number(look, asked.options.len(), place)
    };
    pick_row(look, answer.typed || answer.text.focused)
        .key("own")
        .cursor(Cursor::Text)
        .children(asked.multi_select.then(|| tick(look, answer.typed)))
        .child(scroller)
        .children(end)
        .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(focus.clone(), false))
}

type Move = fn(&mut Form, &[Question]) -> Option<Step>;

fn actions(look: &Look, request: &str, form: &Form, multiple: bool, sent: bool) -> El {
    let press = |button: Button, go: Move| {
        let of = request.to_string();
        button
            .size(Size::Post)
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let ring = tx.focus_visible();
                on_form(app, &of, ring, tx, go);
            })
    };
    let previous = (form.at > 0).then(|| {
        let button = Button::new("previous").label("Previous").variant(Variant::Outline);
        press(button.disabled(sent), Form::back)
    });
    let next = multiple.then(|| {
        let label = if form.last() { "Answer" } else { "Next" };
        let given = form.answers[form.at].given();
        let button = Button::new("next").label(label).disabled(sent || !given);
        press(button, Form::forward).min_w(80.0)
    });
    let skip = Button::new("skip")
        .label("Skip")
        .variant(Variant::Ghost)
        .font(WORDS)
        .muted()
        .disabled(sent);
    let skip = press(skip, |form, all| Some(form.skip(all))).px(15.0);
    row()
        .key("actions")
        .w_full()
        .gap(6.0)
        .items_center()
        .children(previous)
        .children(next)
        .child(skip)
}
