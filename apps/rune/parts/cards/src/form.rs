//! A question card's answers and what each key and button does to them, with
//! nothing drawn. One answer is a press; several are ticked, then sent.

use std::collections::BTreeSet;

use rune::TextEdit;
use serde_json::{Map, Value};
use ui_base::dray_core::events::Question;

/// What of a question has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Choice(usize),
    /// The box for an answer that is not on the list.
    Text,
    /// The question itself: where a step leaves the keyboard.
    Item,
}

/// Where a step left the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Focus(Spot),
    /// Every question is answered or skipped.
    Send,
}

#[derive(Default)]
pub struct Answer {
    pub picked: BTreeSet<usize>,
    pub text: TextEdit,
    /// Whether the text is an answer: a pick where only one is asked for takes it
    /// back, and leaves the words in the box.
    pub typed: bool,
    pub skipped: bool,
}

impl Answer {
    /// Whether anything was picked or typed.
    pub fn given(&self) -> bool {
        self.typed || !self.picked.is_empty()
    }

    fn settled(&self) -> bool {
        self.skipped || self.given()
    }
}

pub struct Form {
    /// The question on screen.
    pub at: usize,
    pub answers: Vec<Answer>,
}

impl Form {
    /// A form with nothing answered yet.
    pub fn new(questions: &[Question]) -> Form {
        Form {
            at: 0,
            answers: questions.iter().map(|_| Answer::default()).collect(),
        }
    }

    /// Lets the boxes go of the caret: one that left the screen with it would
    /// take it back on its return, from wherever it is by then.
    pub fn blur(&mut self) {
        self.answers.iter_mut().for_each(|a| a.text.focused = false);
    }

    /// What a visit to another chat keeps: what was picked, and words that are
    /// an answer. A skip is asked again.
    pub fn put_away(&mut self) {
        self.blur();
        for answer in &mut self.answers {
            answer.skipped = false;
            if !answer.typed && !answer.picked.is_empty() {
                answer.text = TextEdit::default();
            }
        }
    }

    /// The question on screen is the last one.
    pub fn last(&self) -> bool {
        self.at + 1 >= self.answers.len()
    }

    /// Ticks a choice or unticks it. Where one is asked for, it is the pick.
    fn click(&mut self, asked: &Question, choice: usize) {
        let answer = &mut self.answers[self.at];
        answer.skipped = false;
        if !asked.multi_select {
            answer.picked = BTreeSet::from([choice]);
            answer.typed = false;
        } else if !answer.picked.remove(&choice) {
            answer.picked.insert(choice);
        }
    }

    /// A press on a choice. Where one is asked for it answers the question.
    pub fn pick(&mut self, questions: &[Question], choice: usize) -> Option<Step> {
        let asked = &questions[self.at];
        asked.options.get(choice)?;
        self.click(asked, choice);
        (!asked.multi_select).then(|| self.forward(questions))?
    }

    /// The box's words changed.
    pub fn wrote(&mut self, asked: &Question) {
        let answer = &mut self.answers[self.at];
        answer.typed = !answer.text.text.trim().is_empty();
        if answer.typed {
            answer.skipped = false;
            if !asked.multi_select {
                answer.picked.clear();
            }
        }
    }

    /// Where the keyboard starts: on the question, whose keys pick, or in the box
    /// where that is all there is.
    pub fn first(asked: &Question) -> Spot {
        match asked.options.is_empty() {
            true => Spot::Text,
            false => Spot::Item,
        }
    }

    /// On to the next question, or away with the last. It stays on one with no answer.
    pub fn forward(&mut self, questions: &[Question]) -> Option<Step> {
        self.answers[self.at].settled().then(|| self.go(questions))
    }

    /// Past the question on screen. The last goes to the first nothing was said
    /// to, and sends where there is none.
    fn go(&mut self, questions: &[Question]) -> Step {
        if !self.last() {
            self.at += 1;
        } else if let Some(at) = self.answers.iter().position(|a| !a.settled()) {
            self.at = at;
        } else {
            return Step::Send;
        }
        Step::Focus(Form::first(&questions[self.at]))
    }

    /// Back to the question before. None on the first.
    pub fn back(&mut self, questions: &[Question]) -> Option<Step> {
        self.at = self.at.checked_sub(1)?;
        Some(Step::Focus(Form::first(&questions[self.at])))
    }

    /// Past the question on screen with no answer to it.
    pub fn skip(&mut self, questions: &[Question]) -> Step {
        let answer = &mut self.answers[self.at];
        answer.picked.clear();
        answer.typed = false;
        answer.skipped = true;
        self.go(questions)
    }

    /// Where Up and Down go from `spot`. They pick nothing: a press would answer.
    pub fn arrow(&self, asked: &Question, spot: Spot, down: bool) -> Option<Spot> {
        let mut stops: Vec<_> = (0..asked.options.len()).map(Spot::Choice).collect();
        stops.extend(asked.free_text.then_some(Spot::Text));
        let len = stops.len();
        let to = match stops.iter().position(|s| *s == spot) {
            Some(at) => stops[(at + if down { 1 } else { len - 1 }) % len],
            None => *if down { stops.first() } else { stops.last() }?,
        };
        (to != spot).then_some(to)
    }

    /// Right steps on only from a question that is answered or skipped.
    pub fn onward(&mut self, questions: &[Question]) -> Option<Step> {
        if self.last() {
            return None;
        }
        self.forward(questions)
    }

    /// Everything answered, in one line for the post it was asked in.
    pub fn said(&self, questions: &[Question]) -> String {
        let answers = self.answers(questions);
        let said = questions.iter().filter_map(|q| answers.get(&q.question)?.as_str());
        let said = said.collect::<Vec<_>>().join(", ");
        if said.is_empty() { "Skipped".into() } else { said }
    }

    /// The answers by each question's own words, several as one string. One
    /// skipped is left out, which is what skipping means to the harness.
    pub fn answers(&self, questions: &[Question]) -> Map<String, Value> {
        let said = questions.iter().zip(&self.answers).filter_map(|(asked, answer)| {
            let picked = answer.picked.iter().filter_map(|i| asked.options.get(*i));
            let words = picked.map(|o| o.label.as_str());
            let words = words.chain(answer.typed.then_some(answer.text.text.as_str()));
            let words: Vec<_> = words.filter(|w| !w.trim().is_empty()).collect();
            (!words.is_empty()).then(|| (asked.question.clone(), Value::from(words.join(", "))))
        });
        said.collect()
    }
}
