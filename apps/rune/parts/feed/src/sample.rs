//! Two made-up posts, for the Feed's card in Settings › Labs: the page's own
//! drawing, so the picture can't fall behind it.

use std::sync::{Arc, LazyLock};

use rune::{El, col};
use ui_base::App;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, Question, QuestionOption};
use ui_base::dray_core::harness::Harness;
use ui_base::faces::Avatar;

use crate::gather::{About, Body, Fresh, Who};
use crate::items::Item;
use crate::posts::{Post, What};
use crate::{view, words};

const MINUTE: i64 = 60_000;

static QUESTION: LazyLock<Arc<AgentEvent>> = LazyLock::new(|| {
    let option = |label: &str, more: &str| QuestionOption {
        label: label.into(),
        description: Some(more.into()),
        preview: None,
    };
    let question = Question {
        question: "Open the pricing page on annual or monthly?".into(),
        header: None,
        multi_select: false,
        options: vec![
            option("Annual", "Two months free"),
            option("Monthly", "Lower first price"),
        ],
        free_text: true,
    };
    let payload = P::QuestionsAsked {
        request_id: "sample/pricing".into(),
        tool_use_id: String::new(),
        questions: vec![question],
    };
    Arc::new(AgentEvent {
        id: "sample/pricing".into(),
        session_id: "sample/developer".into(),
        harness: Harness::ClaudeCode,
        seq: 0,
        ts: String::new(),
        turn_id: None,
        subagent: None,
        payload,
    })
});

/// A post of `name`'s, from `minutes` ago however long it is looked at.
fn post(app: &App, name: &str, face: (&str, f32, &str), minutes: i64, about: Option<&str>, body: Body) -> Item {
    let key = format!("sample/{name}");
    let (shape, hue, colour) = face;
    Item::new(Fresh {
        post: Post {
            key: key.clone(),
            chat: 0,
            at: app.now - minutes * MINUTE,
            what: What::Ask(key.clone()),
        },
        session: key.clone(),
        who: Who {
            chat: key.clone(),
            bot: Some(key),
            avatar: Some(Avatar {
                shape: shape.into(),
                hue,
                colour: Some(colour.into()),
            }),
            name: name.into(),
        },
        about: about.map(|words| About {
            words: words.into(),
            task: None,
        }),
        body,
    })
}

/// A finished post the reader liked, over a question with its answers. A picture:
/// nothing in it can be pressed or reached, and nothing in it moves.
pub fn draw(app: &App) -> El {
    let said = "December closed at **$42.3k**, up 8%.";
    let said = Body::Said {
        event: None,
        whole: said.into(),
        words: words::cut(said),
        questions: Vec::new(),
        unsaid: Vec::new(),
        media: Vec::new(),
    };
    let mut liked = post(app, "CEO", ("brain", 25.0, "red"), 60, None, said);
    liked.mine.liked = true;
    let about = Some("Pricing page: annual plans");
    let asked = Body::Ask(QUESTION.clone());
    let asked = post(app, "Developer", ("round", 250.0, "blue"), 4, about, asked);
    col()
        .key("feed/sample")
        .w(view::POST)
        .inert()
        .a11y_hidden()
        .child(view::post(app, &liked).key("liked"))
        // Nearer than on the page, or a picture this low loses the second answer.
        .child(view::post(app, &asked).key("asked").mt(-20.0))
}
