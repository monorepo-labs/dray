//! omp's `ask` tool, drawn as Dray's question card.
//!
//! The tool sends one HTML `<form>` and waits for the submitted values by
//! control `name`, as a browser would post them. Dray has no form renderer and
//! wants none in a chat: the forms a model writes are fieldsets of radios and
//! checkboxes with a text box here and there, which is exactly what the
//! question card already draws. So a form is read into questions, and the
//! card's answers are written back as the form's `data`.
//!
//! Read tolerantly, by a tag scan rather than a parser: the input is a model's
//! HTML. A form with nothing this can draw answers `None`, and the read loop
//! cancels it, which omp treats as the reader dismissing the dialog.

use crate::events::{Question, QuestionOption};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// One control the card asks about, by the `name` its answer posts under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub question: String,
    pub kind: Kind,
    /// `(label, value)`, in the form's order. Empty for a text field.
    pub options: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A radio group or a single `<select>`: one value.
    One,
    /// A checkbox group or a multiple `<select>`: an array of values.
    Many,
    /// A text box, a textarea, or anything else typed.
    Text,
    /// A `number` or `range` input, which omp takes as a JSON number.
    Number,
    /// One `<booldeck>` card, answered `true` or `false` under the card's name.
    Bool,
}

impl Field {
    /// Whether omp takes a free-text "Other" answer here: a choice group of two
    /// or more options without one labelled `Other` of its own.
    fn takes_other(&self) -> bool {
        matches!(self.kind, Kind::One | Kind::Many)
            && self.options.len() >= 2
            && !self.options.iter().any(|(label, _)| label.eq_ignore_ascii_case("other"))
    }
}

/// Reads a form into the fields the card asks about, or `None` where it has
/// none.
pub fn parse(html: &str) -> Option<Vec<Field>> {
    let mut scan = Scan::default();
    for token in tokens(html) {
        scan.take(token);
    }

    let mut fields = scan.fields;
    fields.retain(|field| matches!(field.kind, Kind::Text | Kind::Number) || !field.options.is_empty());
    if fields.is_empty() {
        return None;
    }

    // Answers come back keyed by question text, so two fields asking the same
    // words would collide; the second is told apart by its name.
    let mut seen = std::collections::HashSet::new();
    for field in &mut fields {
        if !seen.insert(field.question.clone()) {
            field.question = format!("{} ({})", field.question, field.name);
            seen.insert(field.question.clone());
        }
    }

    Some(fields)
}

/// The card's questions for these fields.
pub fn questions(fields: &[Field]) -> Vec<Question> {
    fields
        .iter()
        .map(|field| Question {
            question: field.question.clone(),
            header: None,
            multi_select: field.kind == Kind::Many,
            free_text: matches!(field.kind, Kind::Text | Kind::Number) || field.takes_other(),
            options: field
                .options
                .iter()
                .map(|(label, _)| QuestionOption {
                    label: label.clone(),
                    description: None,
                    preview: None,
                })
                .collect(),
        })
        .collect()
}

/// The form's `data` for the card's answers, keyed by question text the way
/// every card answers: an option's label, several joined by `", "`, or free
/// text. A question left unanswered posts nothing, or an empty list for a
/// checkbox group, which is what a browser sends for one left blank.
pub fn data(fields: &[Field], answers: &HashMap<String, String>) -> Value {
    let mut data = Map::new();

    for field in fields {
        let answer = answers.get(&field.question).map(|a| a.trim()).unwrap_or("");

        match field.kind {
            Kind::Text => {
                data.insert(field.name.clone(), Value::String(answer.to_string()));
            }
            // A browser's string where it is no number, as omp itself keeps
            // it, so omp's own check names the mistake.
            Kind::Number => {
                data.insert(field.name.clone(), number(answer).unwrap_or_else(|| Value::String(answer.to_string())));
            }
            // A skipped card posts nothing, which is how omp reads a skip.
            Kind::Bool => {
                if let Some(value) = value_of(field, answer) {
                    data.insert(field.name.clone(), Value::Bool(value == "true"));
                }
            }
            Kind::One => {
                if let Some(value) = value_of(field, answer) {
                    data.insert(field.name.clone(), Value::String(value));
                }
            }
            Kind::Many => {
                let mut values: Vec<Value> = Vec::new();
                if !answer.is_empty() {
                    // Whole first: an option label may hold a comma itself.
                    match value_of(field, answer).filter(|_| is_option(field, answer)) {
                        Some(value) => values.push(Value::String(value)),
                        None => {
                            for part in answer.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
                                if let Some(value) = value_of(field, part) {
                                    let value = Value::String(value);
                                    if !values.contains(&value) {
                                        values.push(value);
                                    }
                                }
                            }
                        }
                    }
                }
                data.insert(field.name.clone(), Value::Array(values));
            }
        }
    }

    Value::Object(data)
}

/// A finite number, whole where it is whole: omp compares it as JS would.
fn number(answer: &str) -> Option<Value> {
    if let Ok(whole) = answer.parse::<i64>() {
        return Some(Value::from(whole));
    }
    answer
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
}

fn is_option(field: &Field, answer: &str) -> bool {
    field.options.iter().any(|(label, value)| label == answer || value == answer)
}

/// The value posted for one answer: the option it names, or the answer itself
/// as the group's "Other" where the group takes one.
fn value_of(field: &Field, answer: &str) -> Option<String> {
    if answer.is_empty() {
        return None;
    }
    if let Some((_, value)) = field.options.iter().find(|(label, value)| label == answer || value == answer) {
        return Some(value.clone());
    }
    field.takes_other().then(|| answer.to_string())
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Open { name: String, attrs: HashMap<String, String> },
    Close(String),
    Text(&'a str),
}

/// Splits HTML into tags and the text between them. Comments are dropped;
/// anything that does not close is read as text.
fn tokens(html: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = html;

    while !rest.is_empty() {
        let Some(start) = rest.find('<') else {
            out.push(Token::Text(rest));
            break;
        };
        if start > 0 {
            out.push(Token::Text(&rest[..start]));
        }
        rest = &rest[start..];

        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map(|end| &after[end + 3..]).unwrap_or("");
            continue;
        }

        let Some(end) = tag_end(rest) else {
            out.push(Token::Text(rest));
            break;
        };
        let inner = rest[1..end].trim().trim_end_matches('/').trim();
        rest = &rest[end + 1..];

        if let Some(name) = inner.strip_prefix('/') {
            out.push(Token::Close(name.trim().to_ascii_lowercase()));
            continue;
        }

        let name_len = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
        let name = inner[..name_len].to_ascii_lowercase();
        if name.is_empty() || name.starts_with('!') {
            continue;
        }
        out.push(Token::Open { name, attrs: attributes(&inner[name_len..]) });
    }

    out
}

/// Where the tag at the start of `text` closes, skipping a `>` inside quotes.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (index, c) in text.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(index),
            _ => {}
        }
    }
    None
}

fn attributes(text: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let mut rest = text.trim_start();

    while !rest.is_empty() {
        let key_len = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = rest[..key_len].to_ascii_lowercase();
        rest = rest[key_len..].trim_start();

        let value = if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let end = body.find(q).unwrap_or(body.len());
                    rest = body.get(end + 1..).unwrap_or("");
                    &body[..end]
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    rest = &after[end..];
                    &after[..end]
                }
            }
        } else {
            ""
        };

        if !key.is_empty() {
            attrs.insert(key, decode(value));
        }
        rest = rest.trim_start();
    }

    attrs
}

/// The handful of entities a model writes.
fn decode(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn tidy(text: &str) -> String {
    decode(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The walk over the tokens, keeping what a field's words come from.
#[derive(Default)]
struct Scan {
    fields: Vec<Field>,
    /// The open `<fieldset>`'s `<legend>`, which names the controls inside it.
    legend: Option<String>,
    in_legend: bool,
    /// Text of the open `<label>`, and the controls that sit inside it.
    label: Option<String>,
    label_for: Option<String>,
    label_controls: Vec<Control>,
    /// Labels written apart from their control, by the `id` they name.
    labels_by_id: HashMap<String, String>,
    /// The open `<select>`, its options gathered as they come.
    select: Option<(String, bool, Option<String>)>,
    option: Option<(String, String)>,
    /// The latest stretch of plain text, a fallback question for a control
    /// with no label of its own.
    last_text: Option<String>,
    /// Controls whose words are still to come: each waits for its label.
    waiting: Vec<(Control, Option<String>)>,
    /// The open `<booldeck>`'s yes and no words, which its cards inherit.
    deck: Option<(String, String)>,
    /// The open `<card>`: its name, its yes and no words, its text so far.
    card: Option<(String, String, String, String)>,
}

#[derive(Clone, Debug)]
enum Control {
    /// A radio or checkbox, by its field and its value.
    Choice { name: String, value: String },
    /// A text field, by its name.
    Text { name: String },
}

impl Scan {
    fn take(&mut self, token: Token<'_>) {
        match token {
            Token::Text(text) => {
                let text = tidy(text);
                if text.is_empty() {
                    return;
                }
                if let Some((_, _, _, words)) = self.card.as_mut() {
                    push_words(words, &text);
                } else if self.in_legend {
                    let legend = self.legend.get_or_insert_with(String::new);
                    push_words(legend, &text);
                } else if let Some((_, label)) = self.option.as_mut() {
                    push_words(label, &text);
                } else if let Some(label) = self.label.as_mut() {
                    push_words(label, &text);
                } else {
                    self.last_text = Some(text);
                }
            }
            Token::Open { name, attrs } => self.open(&name, attrs),
            Token::Close(name) => self.close(&name),
        }
    }

    fn open(&mut self, tag: &str, attrs: HashMap<String, String>) {
        let word = |key: &str, default: &str| {
            attrs.get(key).filter(|w| !w.is_empty()).cloned().unwrap_or_else(|| default.to_string())
        };
        match tag {
            "booldeck" => self.deck = Some((word("yes", "Yes"), word("no", "No"))),
            "card" => {
                if let Some((yes, no)) = self.deck.clone() {
                    let name = attrs.get("name").cloned().unwrap_or_default();
                    self.card = Some((name, word("yes", &yes), word("no", &no), String::new()));
                }
            }
            "fieldset" => self.legend = None,
            "legend" => {
                self.legend = Some(String::new());
                self.in_legend = true;
            }
            "label" => {
                self.label = Some(String::new());
                self.label_for = attrs.get("for").cloned();
                self.label_controls.clear();
            }
            "input" => {
                let kind = attrs.get("type").map(|t| t.to_ascii_lowercase()).unwrap_or_else(|| "text".to_string());
                let Some(name) = attrs.get("name").cloned().filter(|n| !n.is_empty()) else {
                    return;
                };
                let control = match kind.as_str() {
                    "hidden" | "submit" | "button" | "reset" | "image" | "file" => return,
                    "number" | "range" => {
                        self.field(&name, Kind::Number);
                        Control::Text { name }
                    }
                    "radio" | "checkbox" => {
                        let value = attrs.get("value").cloned().unwrap_or_else(|| "on".to_string());
                        let many = kind == "checkbox";
                        self.field(&name, if many { Kind::Many } else { Kind::One });
                        Control::Choice { name, value }
                    }
                    _ => {
                        self.field(&name, Kind::Text);
                        Control::Text { name }
                    }
                };
                self.place(control, attrs.get("id").cloned(), attrs.get("placeholder").cloned());
            }
            "textarea" => {
                if let Some(name) = attrs.get("name").cloned().filter(|n| !n.is_empty()) {
                    self.field(&name, Kind::Text);
                    self.place(Control::Text { name }, attrs.get("id").cloned(), attrs.get("placeholder").cloned());
                }
            }
            "select" => {
                if let Some(name) = attrs.get("name").cloned().filter(|n| !n.is_empty()) {
                    let many = attrs.contains_key("multiple");
                    self.field(&name, if many { Kind::Many } else { Kind::One });
                    self.select = Some((name, many, attrs.get("id").cloned()));
                }
            }
            "option" if self.select.is_some() => {
                self.option = Some((attrs.get("value").cloned().unwrap_or_default(), String::new()));
            }
            _ => {}
        }
    }

    fn close(&mut self, tag: &str) {
        match tag {
            "booldeck" => self.deck = None,
            "card" => {
                // omp refuses a nameless card before asking, so none reaches here.
                if let Some((name, yes, no, words)) = self.card.take().filter(|card| !card.0.is_empty()) {
                    let question = if words.is_empty() { name.clone() } else { words };
                    self.fields.push(Field {
                        name,
                        question,
                        kind: Kind::Bool,
                        options: vec![(yes, "true".to_string()), (no, "false".to_string())],
                    });
                }
            }
            "legend" => self.in_legend = false,
            "fieldset" => self.legend = None,
            "label" => {
                let text = self.label.take().unwrap_or_default();
                if let Some(id) = self.label_for.take() {
                    if self.label_controls.is_empty() && !text.is_empty() {
                        self.labels_by_id.insert(id.clone(), text.clone());
                        self.name_waiting(&id, &text);
                    }
                }
                for control in std::mem::take(&mut self.label_controls) {
                    self.name(&control, &text);
                }
            }
            "option" => {
                if let (Some((value, label)), Some((name, _, _))) = (self.option.take(), self.select.as_ref()) {
                    let label = if label.is_empty() { value.clone() } else { label };
                    let value = if value.is_empty() { label.clone() } else { value };
                    let name = name.clone();
                    if let Some(field) = self.fields.iter_mut().find(|f| f.name == name) {
                        field.options.push((label, value));
                    }
                }
            }
            "select" => {
                if let Some((name, _, id)) = self.select.take() {
                    let question = id
                        .and_then(|id| self.labels_by_id.get(&id).cloned())
                        .or_else(|| self.legend.clone().filter(|l| !l.is_empty()))
                        .or_else(|| self.last_text.clone());
                    if let Some(question) = question {
                        self.ask(&name, &question);
                    }
                }
            }
            _ => {}
        }
    }

    /// Opens the field `name` the first time it is met.
    fn field(&mut self, name: &str, kind: Kind) {
        if self.fields.iter().any(|f| f.name == name) {
            return;
        }
        let question = self.legend.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_string());
        self.fields.push(Field { name: name.to_string(), question, kind, options: Vec::new() });
    }

    /// Files a control for its words: the label it sits inside, a label that
    /// names its id, or, for a text box, its placeholder or the text before it.
    fn place(&mut self, control: Control, id: Option<String>, placeholder: Option<String>) {
        if self.label.is_some() {
            self.label_controls.push(control);
            return;
        }
        if let Some(text) = id.as_ref().and_then(|id| self.labels_by_id.get(id).cloned()) {
            self.name(&control, &text);
            return;
        }
        match &control {
            Control::Text { name } => {
                if let Some(text) = placeholder.or_else(|| self.last_text.clone()) {
                    if self.legend.as_deref().unwrap_or("").is_empty() {
                        let name = name.clone();
                        self.ask(&name, &text);
                    }
                }
            }
            Control::Choice { .. } => {
                // A bare radio: its value is all there is to call it, unless a
                // label naming its id turns up later.
                self.name(&control, "");
            }
        }
        if let Some(id) = id {
            self.waiting.push((control, Some(id)));
        }
    }

    fn name_waiting(&mut self, id: &str, text: &str) {
        let waiting: Vec<Control> = self
            .waiting
            .iter()
            .filter(|(_, waiting_id)| waiting_id.as_deref() == Some(id))
            .map(|(control, _)| control.clone())
            .collect();
        for control in waiting {
            self.name(&control, text);
        }
    }

    /// Gives a control its words: an option's label, or a text box's question.
    fn name(&mut self, control: &Control, text: &str) {
        match control {
            Control::Choice { name, value } => {
                let Some(field) = self.fields.iter_mut().find(|f| &f.name == name) else {
                    return;
                };
                let label = if text.is_empty() { value.clone() } else { text.to_string() };
                match field.options.iter_mut().find(|(_, v)| v == value) {
                    Some(option) if !text.is_empty() => option.0 = label,
                    Some(_) => {}
                    None => field.options.push((label, value.clone())),
                }
            }
            Control::Text { name } => {
                if !text.is_empty() {
                    let name = name.clone();
                    self.ask(&name, text);
                }
            }
        }
    }

    /// Sets a field's question where the legend left it unnamed.
    fn ask(&mut self, name: &str, question: &str) {
        if let Some(field) = self.fields.iter_mut().find(|f| f.name == name) {
            if field.question == field.name {
                field.question = question.to_string();
            }
        }
    }
}

fn push_words(target: &mut String, text: &str) {
    if !target.is_empty() {
        target.push(' ');
    }
    target.push_str(text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The form a real model wrote for omp's `ask` tool, from
    /// `fixtures/ask_form.jsonl`.
    const CAPTURED: &str = "<form>\n  <fieldset>\n    <legend>Colour</legend>\n    <label><input type=\"radio\" name=\"colour\" value=\"red\"> Red</label>\n    <label><input type=\"radio\" name=\"colour\" value=\"green\"> Green</label>\n    <label><input type=\"radio\" name=\"colour\" value=\"blue\"> Blue</label>\n  </fieldset>\n  <fieldset>\n    <legend>Sizes (select one or more)</legend>\n    <label><input type=\"checkbox\" name=\"sizes\" value=\"S\"> S</label>\n    <label><input type=\"checkbox\" name=\"sizes\" value=\"M\"> M</label>\n    <label><input type=\"checkbox\" name=\"sizes\" value=\"L\"> L</label>\n  </fieldset>\n</form>";

    #[test]
    fn a_captured_form_reads_as_two_questions() {
        let fields = parse(CAPTURED).expect("fields");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].question, "Colour");
        assert_eq!(fields[0].kind, Kind::One);
        assert_eq!(
            fields[0].options,
            vec![
                ("Red".to_string(), "red".to_string()),
                ("Green".to_string(), "green".to_string()),
                ("Blue".to_string(), "blue".to_string()),
            ]
        );
        assert_eq!(fields[1].question, "Sizes (select one or more)");
        assert_eq!(fields[1].kind, Kind::Many);

        let questions = questions(&fields);
        assert!(questions[1].multi_select);
        assert!(questions[0].free_text, "a group of two or more takes an Other answer");
    }

    /// The card answers in labels; omp wants values, the way the capture's
    /// reply carried them.
    #[test]
    fn answers_post_as_the_form_would() {
        let fields = parse(CAPTURED).unwrap();
        let answers = HashMap::from([
            ("Colour".to_string(), "Green".to_string()),
            ("Sizes (select one or more)".to_string(), "S, L".to_string()),
        ]);
        assert_eq!(data(&fields, &answers), json!({"colour": "green", "sizes": ["S", "L"]}));

        let other = HashMap::from([("Colour".to_string(), "Teal".to_string())]);
        assert_eq!(data(&fields, &other), json!({"colour": "Teal", "sizes": []}));
    }

    #[test]
    fn text_boxes_selects_and_labels_by_id_all_read() {
        let html = r#"<form><p>A couple of things.</p>
            <label for="n">Your name</label><input id="n" name="who" type="text">
            <label>Notes <textarea name="notes"></textarea></label>
            <label for="db">Database</label>
            <select id="db" name="db"><option value="pg">Postgres</option><option>SQLite</option></select>
            <input type="hidden" name="token" value="x">
            </form>"#;
        let fields = parse(html).unwrap();
        let by_name = |n: &str| fields.iter().find(|f| f.name == n).unwrap().clone();

        assert_eq!(by_name("who").question, "Your name");
        assert_eq!(by_name("who").kind, Kind::Text);
        assert_eq!(by_name("notes").question, "Notes");
        assert_eq!(by_name("db").question, "Database");
        assert_eq!(
            by_name("db").options,
            vec![("Postgres".to_string(), "pg".to_string()), ("SQLite".to_string(), "SQLite".to_string())]
        );
        assert!(fields.iter().all(|f| f.name != "token"), "hidden inputs keep their own value");
    }

    /// omp's `ask` posts a number input as a JSON number (`ay` in its
    /// html-form data module) and a card as a boolean, a skipped one omitted.
    #[test]
    fn numbers_post_as_numbers() {
        let fields = parse(r#"<form><label>How many? <input type="number" name="n"></label></form>"#).unwrap();
        assert_eq!(fields[0].kind, Kind::Number);
        assert!(questions(&fields)[0].free_text);
        let at = |a: &str| data(&fields, &HashMap::from([("How many?".to_string(), a.to_string())]));
        assert_eq!(at("0"), json!({"n": 0}));
        assert_eq!(at("2.5"), json!({"n": 2.5}));
        assert_eq!(at("lots"), json!({"n": "lots"}));
    }

    #[test]
    fn a_booldeck_asks_each_card_yes_or_no() {
        let html = r#"<booldeck yes="Fix" no="Ignore">
            <card name="n_plus_one"><p>N+1 queries in /orders</p></card>
            <card name="stale_badge" no="Later"><p>Badge count lags after logout</p></card>
        </booldeck>"#;
        let fields = parse(html).expect("cards");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].question, "N+1 queries in /orders");
        assert_eq!(fields[0].kind, Kind::Bool);
        let questions = questions(&fields);
        assert_eq!(questions[1].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Fix", "Later"]);
        assert!(!questions[0].free_text);

        let answers = HashMap::from([("N+1 queries in /orders".to_string(), "Fix".to_string())]);
        assert_eq!(data(&fields, &answers), json!({"n_plus_one": true}));
        let answers = HashMap::from([("Badge count lags after logout".to_string(), "Later".to_string())]);
        assert_eq!(data(&fields, &answers), json!({"stale_badge": false}));
    }

    #[test]
    fn a_form_with_nothing_to_ask_reads_as_none() {
        assert_eq!(parse("<form><p>Just words</p></form>"), None);
        assert_eq!(parse("not html at all"), None);
    }

    #[test]
    fn a_repeated_question_is_told_apart() {
        let html = r#"<form><fieldset><legend>Pick</legend><input type="radio" name="a" value="1"><input type="radio" name="a" value="2"></fieldset>
            <fieldset><legend>Pick</legend><input type="radio" name="b" value="1"><input type="radio" name="b" value="2"></fieldset></form>"#;
        let fields = parse(html).unwrap();
        assert_eq!(fields[0].question, "Pick");
        assert_eq!(fields[1].question, "Pick (b)");
    }
}
