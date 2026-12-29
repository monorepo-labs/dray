//! A question card's answers and what each key and button does to them: the
//! rules of `@shadcn/react/questionnaire`, with nothing drawn.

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
    /// Whether the text is an answer: a pick on a single-select takes it back,
    /// and leaves the words in the box.
    pub typed: bool,
    pub skipped: bool,
    /// The reader tried to go on with nothing answered.
    tried: bool,
}

impl Answer {
    fn given(&self) -> bool {
        self.typed || !self.picked.is_empty()
    }

    fn settled(&self) -> bool {
        self.skipped || self.given()
    }

    /// Drawn in red.
    pub fn missing(&self) -> bool {
        self.tried && !self.settled()
    }
}

pub struct Form {
    /// The question on screen.
    pub at: usize,
    pub answers: Vec<Answer>,
}

impl Form {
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

    pub fn last(&self) -> bool {
        self.at + 1 >= self.answers.len()
    }

    /// Clicks a choice: a radio takes the pick, a checkbox turns over.
    pub fn click(&mut self, asked: &Question, choice: usize) {
        let answer = &mut self.answers[self.at];
        answer.skipped = false;
        if !asked.multi_select {
            answer.picked = BTreeSet::from([choice]);
            answer.typed = false;
        } else if !answer.picked.remove(&choice) {
            answer.picked.insert(choice);
        }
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

    /// The first choice, or the box where there are none.
    pub fn first(asked: &Question) -> Spot {
        match asked.options.is_empty() {
            true => Spot::Text,
            false => Spot::Choice(0),
        }
    }

    /// Where the keyboard goes to put a missing answer right.
    fn wrong(&self, asked: &Question) -> Step {
        Step::Focus(Form::first(asked))
    }

    /// Next, and Send on the last question. It stays on one with no answer.
    pub fn forward(&mut self, questions: &[Question]) -> Step {
        let answer = &mut self.answers[self.at];
        answer.tried = true;
        if !answer.settled() {
            return self.wrong(&questions[self.at]);
        }
        if self.last() {
            return self.send(questions);
        }
        self.at += 1;
        Step::Focus(Spot::Item)
    }

    /// Sends, or goes to the first question nothing was said to.
    fn send(&mut self, questions: &[Question]) -> Step {
        for (at, answer) in self.answers.iter_mut().enumerate() {
            answer.tried = true;
            if !answer.settled() {
                self.at = at;
                return self.wrong(&questions[at]);
            }
        }
        Step::Send
    }

    pub fn back(&mut self) -> Option<Step> {
        self.at = self.at.checked_sub(1)?;
        Some(Step::Focus(Spot::Item))
    }

    pub fn skip(&mut self, questions: &[Question]) -> Step {
        let answer = &mut self.answers[self.at];
        answer.picked.clear();
        answer.typed = false;
        answer.skipped = true;
        if self.last() {
            return self.send(questions);
        }
        self.at += 1;
        Step::Focus(Spot::Item)
    }

    /// Whether Return on `spot` goes on rather than doing nothing.
    pub fn answered_at(&self, spot: Spot) -> bool {
        let answer = &self.answers[self.at];
        match spot {
            Spot::Choice(i) => answer.picked.contains(&i),
            Spot::Text => answer.typed,
            Spot::Item => false,
        }
    }

    /// Where Up and Down go from `spot`, picking the radio they land on.
    pub fn arrow(&mut self, asked: &Question, spot: Spot, down: bool) -> Option<Spot> {
        let answer = &self.answers[self.at];
        let mut stops: Vec<_> = (0..asked.options.len()).map(Spot::Choice).collect();
        stops.extend(asked.free_text.then_some(Spot::Text));
        let len = stops.len();
        let to = match stops.iter().position(|s| *s == spot) {
            Some(at) => stops[(at + if down { 1 } else { len - 1 }) % len],
            None => {
                let given = stops.iter().find(|s| self.answered_at(**s));
                *given.or(if down { stops.first() } else { stops.last() })?
            }
        };
        if to == spot {
            return None;
        }
        if let (Spot::Choice(to), false) = (to, asked.multi_select) {
            // A skipped question's radios are no group to a browser, so arrows
            // don't move between them.
            if answer.skipped && matches!(spot, Spot::Choice(_)) {
                return None;
            }
            self.click(asked, to);
        }
        Some(to)
    }

    /// Where Left and Right go from one radio: only ever to another.
    pub fn sideways(&mut self, asked: &Question, from: usize, right: bool) -> Option<Spot> {
        let len = asked.options.len();
        if len < 2 || self.answers[self.at].skipped {
            return None;
        }
        let to = (from + if right { 1 } else { len - 1 }) % len;
        self.click(asked, to);
        Some(Spot::Choice(to))
    }

    /// Right steps on only from a question that is answered or skipped.
    pub fn onward(&mut self) -> Option<Step> {
        if self.last() || !self.answers[self.at].settled() {
            return None;
        }
        self.at += 1;
        Some(Step::Focus(Spot::Item))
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
