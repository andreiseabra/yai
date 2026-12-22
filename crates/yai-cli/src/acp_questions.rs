//! `ask_user` in an editor (`docs/plano/15-interacao-guiada.md` §1.6): a form
//! where the editor draws one, a numbered question in the chat where not.

use std::collections::{BTreeMap, HashSet};

use agent_client_protocol::v1::schema::{
    ElicitationContentValue, ElicitationSchema, EnumOption, MultiSelectPropertySchema,
    StringPropertySchema,
};
use yai_protocol::{Answer, Language, Question, QuestionKind};

use crate::tui::markdown::visible;

/// What the core accepts of one's own words.
const MAX_WORDS: usize = 4000;

/// An answer the core will take: no option twice, no text too long.
fn fit(mut selected: Vec<String>, other: Option<String>) -> Answer {
    let mut seen = HashSet::new();
    selected.retain(|label| seen.insert(label.clone()));
    let other_text = other.map(|text| text.chars().take(MAX_WORDS).collect());
    match selected.is_empty() && other_text.is_none() {
        true => skipped(),
        false => Answer {
            selected,
            other_text,
            skipped: false,
        },
    }
}

pub type Answers = BTreeMap<String, Answer>;

fn say(language: Language, pt: &'static str, en: &'static str) -> &'static str {
    match language {
        Language::PtBr => pt,
        Language::En => en,
    }
}

fn skipped() -> Answer {
    Answer {
        skipped: true,
        ..Answer::default()
    }
}

pub fn all_skipped(questions: &[Question]) -> Answers {
    questions
        .iter()
        .map(|q| (q.id.clone(), skipped()))
        .collect()
}

fn labelled(option: &yai_protocol::QuestionOption) -> String {
    let about = option.description.as_deref();
    let about = about.map_or_else(String::new, |d| format!(" — {}", visible(d)));
    format!("{}{about}", visible(&option.label))
}

/// The form, with fields named by position: the model's ids could collide.
pub fn form(questions: &[Question], language: Language) -> ElicitationSchema {
    let mut schema = ElicitationSchema::new();
    for (i, question) in questions.iter().enumerate() {
        let header = visible(&question.header);
        let asked = visible(&question.question);
        let free = || {
            StringPropertySchema::new()
                .title(header.clone())
                .description(asked.clone())
        };
        let options: Vec<EnumOption> = question
            .options
            .iter()
            .map(|o| EnumOption::new(o.label.clone(), labelled(o)))
            .collect();
        let name = format!("q{i}");
        schema = match question.kind {
            QuestionKind::Text => schema.property(name, free(), false),
            QuestionKind::Choice => {
                let schema = match question.multi_select {
                    true => schema.property(
                        name.clone(),
                        MultiSelectPropertySchema::titled(options)
                            .title(header.clone())
                            .description(asked.clone()),
                        false,
                    ),
                    false => schema.property(name.clone(), free().one_of(options), false),
                };
                match question.allow_other {
                    true => schema.property(
                        format!("{name}_other"),
                        StringPropertySchema::new()
                            .title(format!("{header}: {}", say(language, "outro", "other"))),
                        false,
                    ),
                    false => schema,
                }
            }
        };
    }
    schema
}

/// What came back from the form; what is not an offered option is dropped.
pub fn from_form(
    questions: &[Question],
    content: &BTreeMap<String, ElicitationContentValue>,
) -> Answers {
    let text = |name: &str| match content.get(name) {
        Some(ElicitationContentValue::String(value)) => Some(value.trim().to_owned()),
        _ => None,
    };
    let answer = |(i, question): (usize, &Question)| {
        let name = format!("q{i}");
        let offered = |label: &String| question.options.iter().any(|o| o.label == *label);
        let chosen: Vec<String> = match content.get(&name) {
            Some(ElicitationContentValue::String(value)) => vec![value.clone()],
            Some(ElicitationContentValue::StringArray(values)) => values.clone(),
            _ => Vec::new(),
        };
        let mut selected: Vec<String> = chosen.into_iter().filter(offered).collect();
        if !question.multi_select {
            selected.truncate(1);
        }
        let other = match question.kind {
            QuestionKind::Text => text(&name),
            QuestionKind::Choice if question.allow_other => text(&format!("{name}_other")),
            QuestionKind::Choice => None,
        }
        .filter(|t| !t.is_empty());
        // One choice only: one's own words win over the list.
        if other.is_some() && !question.multi_select {
            selected.clear();
        }
        let answer = fit(selected, other);
        (question.id.clone(), answer)
    };
    questions.iter().enumerate().map(answer).collect()
}

/// The questions as a message of the chat.
pub fn as_text(questions: &[Question], language: Language) -> String {
    let mut out = String::from(say(language, "A Yai pergunta:", "Yai asks:"));
    for (i, question) in questions.iter().enumerate() {
        let number = match questions.len() {
            1 => String::new(),
            _ => format!("{}) ", i + 1),
        };
        out.push_str(&format!("\n\n{number}{}", visible(&question.question)));
        for (n, option) in question.options.iter().enumerate() {
            out.push_str(&format!("\n{}. {}", n + 1, labelled(option)));
        }
    }
    let how = match questions.len() {
        1 => say(
            language,
            "Responda com o número, com as suas palavras ou \"pular\".",
            "Answer with the number, in your own words or \"skip\".",
        ),
        _ => say(
            language,
            "Responda uma linha por pergunta: o número, as suas palavras ou \"pular\".",
            "Answer one line per question: the number, your own words or \"skip\".",
        ),
    };
    out.push_str(&format!("\n\n{how}"));
    out
}

/// The next message of the user, read as the answers.
pub fn from_text(questions: &[Question], reply: &str) -> Answers {
    let lines: Vec<&str> = match questions.len() {
        1 => vec![reply.trim()],
        _ => reply
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect(),
    };
    let answer = |(i, question): (usize, &Question)| {
        let line = lines.get(i).copied().unwrap_or_default();
        (question.id.clone(), read(question, line))
    };
    questions.iter().enumerate().map(answer).collect()
}

fn read(question: &Question, line: &str) -> Answer {
    let word = line.to_lowercase();
    if line.is_empty() || word == "pular" || word == "skip" {
        return skipped();
    }
    // `2`, or `1, 3` where several may be marked; anything else is words.
    let numbers: Option<Vec<String>> = line
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let n: usize = part.trim_end_matches(['.', ')']).parse().ok()?;
            let option = question.options.get(n.checked_sub(1)?)?;
            Some(option.label.clone())
        })
        .collect();
    // The exact name first: a label may itself be a number.
    let named = question
        .options
        .iter()
        .find(|o| o.label.to_lowercase() == word)
        .map(|o| vec![o.label.clone()]);
    match named.or(numbers.filter(|n| !n.is_empty())) {
        Some(selected) if question.multi_select || selected.len() == 1 => fit(selected, None),
        _ if question.allow_other || question.kind == QuestionKind::Text => {
            fit(Vec::new(), Some(line.to_owned()))
        }
        _ => skipped(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yai_protocol::QuestionOption;

    fn question(id: &str, multi_select: bool) -> Question {
        let option = |label: &str| QuestionOption {
            label: label.into(),
            description: None,
        };
        Question {
            id: id.into(),
            header: "Cor".into(),
            question: "Qual cor?".into(),
            kind: QuestionKind::Choice,
            multi_select,
            options: vec![option("Azul"), option("Verde")],
            allow_other: true,
            suggested: None,
        }
    }

    #[test]
    fn a_reply_in_the_chat_is_read_as_numbers_names_or_words() {
        let one = [question("a", false)];
        assert_eq!(from_text(&one, " 2 ")["a"].selected, ["Verde"]);
        assert_eq!(from_text(&one, "azul")["a"].selected, ["Azul"]);
        assert!(from_text(&one, "pular")["a"].skipped);
        for words in ["9", "1, 2", "um roxo"] {
            assert_eq!(
                from_text(&one, words)["a"].other_text.as_deref(),
                Some(words)
            );
        }
        let two = [question("a", false), question("b", true)];
        let said = from_text(&two, "1\n1, 2");
        assert_eq!(said["a"].selected, ["Azul"]);
        assert_eq!(said["b"].selected, ["Azul", "Verde"]);
        assert!(from_text(&two, "1")["b"].skipped);
        assert_eq!(from_text(&two, "1\n\n2")["b"].selected, ["Verde"]);
        let marked = from_text(&two, "1\n1, 2, 1");
        assert_eq!(marked["b"].selected, ["Azul", "Verde"]);
        assert_eq!(
            from_text(&two, "1\n,")["b"].other_text.as_deref(),
            Some(",")
        );
        let long = "a".repeat(MAX_WORDS + 9);
        let kept = from_text(&one, &long)["a"].other_text.clone();
        assert_eq!(kept.map(|t| t.len()), Some(MAX_WORDS));
        let mut numbered = question("a", false);
        numbered.options[0].label = "2".into();
        numbered.options[1].label = "1".into();
        assert_eq!(from_text(&[numbered], "1")["a"].selected, ["1"]);
    }

    #[test]
    fn a_form_keeps_only_what_was_offered() {
        let asked = [question("a", false), question("b", true)];
        let text = |s: &str| ElicitationContentValue::String(s.into());
        let content = BTreeMap::from([
            ("q0".to_owned(), text("Roxo")),
            (
                "q1".to_owned(),
                ElicitationContentValue::StringArray(vec!["Verde".into(), "Roxo".into()]),
            ),
            ("q1_other".to_owned(), text(" rosa ")),
        ]);
        let said = from_form(&asked, &content);
        assert!(said["a"].skipped);
        assert_eq!(said["b"].selected, ["Verde"]);
        assert_eq!(said["b"].other_text.as_deref(), Some("rosa"));
    }
}
