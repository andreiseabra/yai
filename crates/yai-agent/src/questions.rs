//! `ask_user` (`docs/plano/15-interacao-guiada.md` §1): what may be asked and
//! what counts as an answer.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;
use serde_json::{Value, json};
use yai_protocol::{
    Answer, PermissionRule, Question, QuestionKind, QuestionOption, ToolDefinition,
};

/// By the id of each question.
pub type Answers = BTreeMap<String, Answer>;

const MAX_ANSWER: usize = 4000;

pub(crate) fn definition() -> ToolDefinition {
    let text = |max: usize| json!({ "type": "string", "maxLength": max });
    ToolDefinition {
        name: "ask_user".into(),
        description: "Ask the user when the answer changes the work and cannot be found by \
                      reading or running anything. Put the recommended option first. Never ask \
                      for passwords or keys."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 4,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": text(40),
                            "header": text(12),
                            "question": text(300),
                            "kind": { "type": "string", "enum": ["choice", "text"] },
                            "multi_select": { "type": "boolean" },
                            "options": {
                                "type": "array",
                                "minItems": 2,
                                "maxItems": 4,
                                "items": {
                                    "type": "object",
                                    "properties": { "label": text(80), "description": text(200) },
                                    "required": ["label"],
                                    "additionalProperties": false,
                                },
                            },
                            "allow_other": { "type": "boolean" },
                            "suggested": text(200),
                        },
                        "required": ["id", "header", "question"],
                        "additionalProperties": false,
                    },
                },
            },
            "required": ["questions"],
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    questions: Vec<Question>,
}

/// Shown on screen: within the limit and unable to drive a terminal.
fn shown(what: &str, text: &str, max: usize) -> Result<(), String> {
    if text.trim().is_empty() || text.chars().count() > max || text.contains(char::is_control) {
        return Err(format!(
            "invalid arguments: {what} must be one line of 1 to {max} characters"
        ));
    }
    Ok(())
}

fn check(question: &Question) -> Result<(), String> {
    shown("id", &question.id, 40)?;
    shown("header", &question.header, 12)?;
    shown("question", &question.question, 300)?;
    if let Some(suggested) = &question.suggested {
        shown("suggested", suggested, 200)?;
    }
    let count = question.options.len();
    if question.kind == QuestionKind::Text {
        return if count == 0 {
            Ok(())
        } else {
            Err("invalid arguments: a text question has no options".into())
        };
    }
    if !(2..=4).contains(&count) {
        return Err("invalid arguments: give 2 to 4 options".into());
    }
    let mut labels = HashSet::new();
    for QuestionOption { label, description } in &question.options {
        shown("label", label, 80)?;
        if let Some(description) = description {
            shown("description", description, 200)?;
        }
        if !labels.insert(label) {
            return Err("invalid arguments: option labels must differ".into());
        }
    }
    Ok(())
}

/// The questions of a call, or what the model has to fix.
pub fn parse(arguments: &Value) -> Result<Vec<Question>, String> {
    let questions = Arguments::deserialize(arguments)
        .map_err(|e| format!("invalid arguments: {e}"))?
        .questions;
    if !(1..=4).contains(&questions.len()) {
        return Err("invalid arguments: ask 1 to 4 questions".into());
    }
    let mut ids = HashSet::new();
    for question in &questions {
        check(question)?;
        if !ids.insert(&question.id) {
            return Err("invalid arguments: question ids must differ".into());
        }
    }
    Ok(questions)
}

fn fits(question: &Question, answer: &Answer) -> bool {
    let selected: HashSet<_> = answer.selected.iter().collect();
    let other = answer.other_text.as_deref();
    if answer.skipped {
        return selected.is_empty() && other.is_none();
    }
    if other.is_some_and(|text| text.trim().is_empty() || text.chars().count() > MAX_ANSWER) {
        return false;
    }
    if question.kind == QuestionKind::Text {
        return selected.is_empty() && other.is_some();
    }
    let given = selected.len() + usize::from(other.is_some());
    selected.len() == answer.selected.len()
        && selected
            .iter()
            .all(|label| question.options.iter().any(|o| o.label == **label))
        && (other.is_none() || question.allow_other)
        && if question.multi_select {
            given >= 1
        } else {
            given == 1
        }
}

/// Every question answered or skipped, and nothing else.
pub fn validate(questions: &[Question], answers: &Answers) -> Result<(), String> {
    if answers.len() != questions.len() {
        return Err("answer every question, and only those".into());
    }
    for question in questions {
        match answers.get(&question.id) {
            Some(answer) if fits(question, answer) => {}
            _ => return Err(format!("the answer to `{}` does not fit it", question.id)),
        }
    }
    Ok(())
}

fn skipped() -> Answer {
    Answer {
        skipped: true,
        ..Answer::default()
    }
}

pub fn skip_all(questions: &[Question]) -> Answers {
    questions
        .iter()
        .map(|q| (q.id.clone(), skipped()))
        .collect()
}

/// The first option, or the suggestion, of each question.
pub fn first_of_each(questions: &[Question]) -> Answers {
    questions
        .iter()
        .map(|question| {
            let answer = match (question.options.first(), &question.suggested) {
                (Some(option), _) => Answer {
                    selected: vec![option.label.clone()],
                    ..Answer::default()
                },
                (None, Some(text)) => Answer {
                    other_text: Some(text.clone()),
                    ..Answer::default()
                },
                (None, None) => skipped(),
            };
            (question.id.clone(), answer)
        })
        .collect()
}

/// What the model reads back.
pub fn result(answers: &Answers) -> String {
    json!({ "answers": answers }).to_string()
}
