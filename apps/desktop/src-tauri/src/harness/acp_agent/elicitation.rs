//! ACP `elicitation/create` forms, drawn as Dray's question card.
//!
//! An agent asks the reader through a form only when the client advertises
//! `elicitation.form`, which `driver::handshake` does; without it omp's ask
//! tool, its confirms and its plan approval all answer themselves. The form is
//! MCP's: a flat `requestedSchema` whose properties are strings (free, or a
//! pick from `enum`/`oneOf`), arrays of picks, booleans and numbers.
//!
//! Read from the schema alone, never one agent's key names: each property is a
//! question, bar a free-text field sitting beside a pick (`q0_custom` on
//! OpenCode, `q0__other` on omp), which becomes that question's typed answer.
//! A form of one property is asked in its `message`, which is where omp puts
//! a select's or a confirm's whole question.

use crate::events::{Question, QuestionOption};
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const YES: &str = "Yes";
const NO: &str = "No";

/// How one property is filled, which is how its answer is spelled back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pick,
    Picks,
    Bool,
    Number,
    Integer,
    Text,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Pick => "pick",
            Kind::Picks => "picks",
            Kind::Bool => "bool",
            Kind::Number => "number",
            Kind::Integer => "integer",
            Kind::Text => "text",
        }
    }
}

/// The card's questions, and what [`answer`] needs to map its answers back:
/// per question text, `{key, kind, values: {label: const}, custom}`.
///
/// `line` is the request as it arrived: properties are asked in the order the
/// agent wrote them, which a parsed `Value` (a sorted map here) has lost.
/// `None` for a form the card can't draw: a URL to open, or a field that is
/// neither text, a pick, a yes/no nor a number.
pub fn read(params: &Value, line: &str) -> Option<(Vec<Question>, Value)> {
    if params.get("mode").and_then(Value::as_str).is_some_and(|m| m != "form") {
        return None;
    }
    let props = params.pointer("/requestedSchema/properties")?.as_object()?;
    let order = key_order(line);
    let mut keys: Vec<&String> = props.keys().collect();
    keys.sort_by_key(|k| (order.iter().position(|o| o == *k).unwrap_or(usize::MAX), k.len(), k.as_str()));

    let picks: Vec<&String> = keys.iter().copied().filter(|k| has_choices(&props[*k])).collect();
    let companion_of = |key: &str| -> Option<&String> {
        if !is_plain_text(&props[key]) {
            return None;
        }
        picks.iter().copied().find(|pick| {
            key.strip_prefix(pick.as_str()).is_some_and(|rest| {
                let rest = rest.to_ascii_lowercase();
                rest.starts_with(['_', '-']) && (rest.contains("other") || rest.contains("custom"))
            })
        })
    };
    let customs: HashMap<&String, &String> = keys.iter().filter_map(|k| Some((companion_of(k)?, *k))).collect();
    let asked: Vec<&String> = keys.into_iter().filter(|k| companion_of(k).is_none()).collect();
    if asked.is_empty() {
        return None;
    }

    let message = params.get("message").and_then(Value::as_str).map(str::trim).filter(|m| !m.is_empty());
    let mut questions = Vec::new();
    let mut lookup = Map::new();
    for key in &asked {
        let field = &props[*key];
        let custom = customs.get(key).map(|c| c.to_string());
        let (kind, options, values) = shape(field)?;
        let (mut question, header) = wording(field, key, (asked.len() == 1).then_some(message).flatten());
        if lookup.contains_key(&question) {
            question = format!("{question} ({key})");
        }
        let free_text = match kind {
            Kind::Pick | Kind::Picks => custom.is_some(),
            Kind::Bool => false,
            Kind::Number | Kind::Integer | Kind::Text => true,
        };
        lookup.insert(
            question.clone(),
            json!({"key": key, "kind": kind.name(), "values": values, "custom": custom}),
        );
        questions.push(Question {
            question,
            header,
            multi_select: kind == Kind::Picks,
            options,
            free_text,
        });
    }
    Some((questions, Value::Object(lookup)))
}

/// A property's kind, the card's options for it, and each option's value.
fn shape(field: &Value) -> Option<(Kind, Vec<QuestionOption>, Map<String, Value>)> {
    let kind = match field.get("type").and_then(Value::as_str) {
        Some("string") | None if has_choices(field) => Kind::Pick,
        Some("string") => Kind::Text,
        Some("array") => Kind::Picks,
        Some("boolean") => Kind::Bool,
        Some("number") => Kind::Number,
        Some("integer") => Kind::Integer,
        _ => return None,
    };
    let mut values = Map::new();
    let options = match kind {
        Kind::Bool => {
            values.insert(YES.into(), json!(true));
            values.insert(NO.into(), json!(false));
            [YES, NO].map(|label| QuestionOption { label: label.into(), description: None, preview: None }).into()
        }
        Kind::Pick => choices(field, &mut values),
        Kind::Picks => choices(field.get("items")?, &mut values),
        _ => Vec::new(),
    };
    if matches!(kind, Kind::Picks) && options.is_empty() {
        return None;
    }
    Some((kind, options, values))
}

/// The picks a schema offers: `oneOf`/`anyOf` of `{const, title}`, or `enum`
/// with `enumNames` as their labels where it has them.
fn choices(schema: &Value, values: &mut Map<String, Value>) -> Vec<QuestionOption> {
    let mut options = Vec::new();
    let mut add = |value: Value, label: Option<&str>, description: Option<&str>| {
        let label = label
            .map(str::to_string)
            .or_else(|| value.as_str().map(str::to_string))
            .unwrap_or_else(|| value.to_string());
        if values.contains_key(&label) {
            return;
        }
        values.insert(label.clone(), value);
        options.push(QuestionOption {
            label,
            description: description.map(str::to_string),
            preview: None,
        });
    };
    let listed = ["oneOf", "anyOf"].iter().find_map(|k| schema.get(*k)?.as_array());
    if let Some(listed) = listed {
        for choice in listed {
            let Some(value) = choice.get("const") else { continue };
            let text = |k: &str| choice.get(k).and_then(Value::as_str);
            add(value.clone(), text("title"), text("description"));
        }
    } else if let Some(listed) = schema.get("enum").and_then(Value::as_array) {
        let names = schema.get("enumNames").and_then(Value::as_array);
        for (i, value) in listed.iter().enumerate() {
            let name = names.and_then(|n| n.get(i)).and_then(Value::as_str);
            add(value.clone(), name, None);
        }
    }
    options
}

fn has_choices(field: &Value) -> bool {
    let listed = |schema: &Value| ["oneOf", "anyOf", "enum"].iter().any(|k| schema.get(*k).is_some_and(Value::is_array));
    listed(field) || field.get("items").is_some_and(listed)
}

fn is_plain_text(field: &Value) -> bool {
    field.get("type").and_then(Value::as_str) == Some("string") && !has_choices(field)
}

/// The question a property asks, and a short header where the schema has one
/// beside it. A form's one untitled property is asked in the form's message,
/// as omp's select, confirm and input are; a titled one's message is only
/// "Fill in the form". Of a field's title and description, the question is
/// the one that reads as one: OpenCode asks in `description`, omp in `title`.
fn wording(field: &Value, key: &str, message: Option<&str>) -> (String, Option<String>) {
    let text = |k: &str| field.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let (title, description) = (text("title"), text("description"));
    if let (Some(message), None) = (message, title) {
        return (message.to_string(), None);
    }
    let (question, other) = match (title, description) {
        (Some(t), Some(d)) if d.ends_with('?') && !t.ends_with('?') => (d, Some(t)),
        (Some(t), Some(d)) if t.ends_with('?') || t.len() >= d.len() => (t, Some(d)),
        (Some(t), Some(d)) => (d, Some(t)),
        (Some(one), None) | (None, Some(one)) => (one, None),
        (None, None) => (key, None),
    };
    let header = other.filter(|h| h.len() <= 40 && *h != question).map(str::to_string);
    (question.to_string(), header)
}

/// The `elicitation/create` result for the card's answers, keyed by question
/// text as every card answers. Nothing answered is a `decline`: the reader
/// skipped the form.
pub fn answer(lookup: &Value, answers: &HashMap<String, String>) -> Value {
    let mut content = Map::new();
    for (question, said) in answers {
        let Some(spec) = lookup.get(question) else { continue };
        let Some(key) = spec["key"].as_str() else { continue };
        let custom = spec["custom"].as_str();
        let pick = |label: &str| spec["values"].get(label.trim()).cloned();
        match spec["kind"].as_str().unwrap_or("text") {
            "picks" => {
                let (picked, typed): (Vec<&str>, Vec<&str>) =
                    said.split(',').map(str::trim).filter(|s| !s.is_empty()).partition(|s| pick(s).is_some());
                content.insert(key.to_string(), Value::Array(picked.iter().filter_map(|s| pick(s)).collect()));
                if let (Some(custom), false) = (custom, typed.is_empty()) {
                    content.insert(custom.to_string(), json!(typed.join(", ")));
                }
            }
            "pick" | "bool" => match (pick(said), custom) {
                (Some(value), _) => {
                    content.insert(key.to_string(), value);
                }
                (None, Some(custom)) => {
                    content.insert(custom.to_string(), json!(said));
                }
                (None, None) => {}
            },
            "number" => {
                if let Some(n) = said.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
                    content.insert(key.to_string(), Value::Number(n));
                }
            }
            "integer" => {
                if let Ok(n) = said.trim().parse::<i64>() {
                    content.insert(key.to_string(), json!(n));
                }
            }
            _ => {
                content.insert(key.to_string(), json!(said));
            }
        }
    }
    if content.is_empty() {
        return json!({"action": "decline"});
    }
    json!({"action": "accept", "content": content})
}

/// The keys of `params.requestedSchema.properties` in the order `line` writes
/// them. Empty where the line doesn't parse that way.
fn key_order(line: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Line {
        params: Params,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        requested_schema: Schema,
    }
    #[derive(Deserialize)]
    struct Schema {
        properties: Keys,
    }
    struct Keys(Vec<String>);
    impl<'de> Deserialize<'de> for Keys {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Keys;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("an object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                    let mut keys = Vec::new();
                    while let Some((key, IgnoredAny)) = map.next_entry::<String, IgnoredAny>()? {
                        keys.push(key);
                    }
                    Ok(Keys(keys))
                }
            }
            d.deserialize_map(V)
        }
    }
    serde_json::from_str::<Line>(line)
        .map(|l| l.params.requested_schema.properties.0)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(params: Value) -> (Vec<Question>, Value) {
        let line = json!({"jsonrpc": "2.0", "id": 3, "method": "elicitation/create", "params": params}).to_string();
        read(&params, &line).expect("a form the card draws")
    }

    /// omp's ask tool: `q<i>` asks in `title`, a header in `description`, and
    /// `q<i>__other` takes typed text. Asked order is the line's, `q10` after
    /// `q2`.
    #[test]
    fn omps_ask_dialog_reads_in_asked_order() {
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"elicitation/create","params":{"mode":"form","sessionId":"s","message":"Answer 2 questions","requestedSchema":{"type":"object","properties":{"q0":{"type":"string","title":"Which color?","description":"Color","oneOf":[{"const":"Red","title":"Red","description":"Warm."},{"const":"Blue","title":"Blue"}]},"q0__other":{"type":"string","title":"Other (type your own)"},"q1":{"type":"array","title":"Which extras?","items":{"anyOf":[{"const":"A","title":"A"},{"const":"B","title":"B"}]}},"q1__other":{"type":"string","title":"Other (type your own)"}}}}}"#;
        let params: Value = serde_json::from_str::<Value>(line).unwrap()["params"].clone();
        let (questions, lookup) = read(&params, line).unwrap();
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].question, "Which color?");
        assert_eq!(questions[0].header.as_deref(), Some("Color"));
        assert!(questions[0].free_text && !questions[0].multi_select);
        assert_eq!(questions[0].options[0].description.as_deref(), Some("Warm."));
        assert!(questions[1].multi_select);

        let answers = HashMap::from([
            ("Which color?".to_string(), "Green".to_string()),
            ("Which extras?".to_string(), "A, B, my own".to_string()),
        ]);
        assert_eq!(
            answer(&lookup, &answers),
            json!({"action": "accept", "content": {"q0__other": "Green", "q1": ["A", "B"], "q1__other": "my own"}})
        );
    }

    /// OpenCode's spelling — the question in `description`, `_custom` beside —
    /// reads the same way.
    #[test]
    fn opencodes_form_reads_too() {
        let (questions, lookup) = asked(json!({
            "mode": "form", "message": "Questions",
            "requestedSchema": {"type": "object", "properties": {
                "q0": {"type": "string", "title": "Color", "description": "Which color?",
                       "oneOf": [{"const": "Red", "title": "Red"}, {"const": "Blue", "title": "Blue"}]},
                "q0_custom": {"type": "string", "title": "Color (other)"},
            }},
        }));
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "Which color?");
        let answers = HashMap::from([("Which color?".to_string(), "Blue".to_string())]);
        assert_eq!(answer(&lookup, &answers)["content"], json!({"q0": "Blue"}));
    }

    /// omp's plan approval, captured: a select, one untitled `value`, the
    /// question and the plan's head in the message, a closed list.
    #[test]
    fn a_select_asks_in_its_message_and_takes_no_typed_text() {
        let line = include_str!("fixtures/omp_plan_approval.jsonl").trim();
        let params = serde_json::from_str::<Value>(line).unwrap()["params"].clone();
        let (questions, lookup) = read(&params, line).unwrap();
        assert!(questions[0].question.starts_with("Approve plan \"hello-txt\""));
        assert!(!questions[0].free_text);
        let labels: Vec<_> = questions[0].options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["Approve and execute", "Refine plan"]);
        let answers = HashMap::from([(questions[0].question.clone(), "Approve and execute".to_string())]);
        assert_eq!(
            answer(&lookup, &answers),
            json!({"action": "accept", "content": {"value": "Approve and execute"}})
        );
    }

    #[test]
    fn a_confirm_is_yes_or_no_and_a_skip_declines() {
        let (questions, lookup) = asked(json!({
            "message": "Delete build/?",
            "requestedSchema": {"type": "object", "properties": {"value": {"type": "boolean"}}},
        }));
        assert_eq!(questions[0].question, "Delete build/?");
        assert_eq!(questions[0].options.len(), 2);
        let yes = HashMap::from([("Delete build/?".to_string(), "Yes".to_string())]);
        assert_eq!(answer(&lookup, &yes)["content"], json!({"value": true}));
        assert_eq!(answer(&lookup, &HashMap::new()), json!({"action": "decline"}));
    }

    #[test]
    fn text_and_numbers_go_back_typed() {
        let (questions, lookup) = asked(json!({
            "message": "Fill in the form",
            "requestedSchema": {"type": "object", "properties": {
                "name": {"type": "string", "title": "Name"},
                "count": {"type": "integer", "title": "How many?"},
            }},
        }));
        assert_eq!(questions.len(), 2);
        let answers = HashMap::from([
            ("Name".to_string(), "Ada".to_string()),
            ("How many?".to_string(), "3".to_string()),
        ]);
        assert_eq!(answer(&lookup, &answers)["content"], json!({"name": "Ada", "count": 3}));
    }

    /// The form omp 19.8 sent for its ask tool, captured: one titled pick,
    /// its typed answer beside it, and a message that says nothing.
    #[test]
    fn omps_captured_form_reads_and_answers() {
        let line = include_str!("fixtures/omp_elicitation.jsonl").trim();
        let params = serde_json::from_str::<Value>(line).unwrap()["params"].clone();
        let (questions, lookup) = read(&params, line).unwrap();
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "Color Preference");
        assert!(questions[0].free_text);
        let labels: Vec<_> = questions[0].options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["Red", "Blue"]);
        let picked = HashMap::from([("Color Preference".to_string(), "Blue".to_string())]);
        assert_eq!(answer(&lookup, &picked)["content"], json!({"color": "Blue"}));
        let typed = HashMap::from([("Color Preference".to_string(), "Teal".to_string())]);
        assert_eq!(answer(&lookup, &typed)["content"], json!({"color__other": "Teal"}));
    }

    #[test]
    fn a_form_the_card_cannot_draw_is_refused() {
        let url = json!({"mode": "url", "url": "https://example.com", "message": "Sign in"});
        assert!(read(&url, "").is_none());
        let nested = json!({"requestedSchema": {"properties": {"o": {"type": "object"}}}});
        assert!(read(&nested, "").is_none());
    }
}
