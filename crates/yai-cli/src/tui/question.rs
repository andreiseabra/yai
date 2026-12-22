//! The question card (`docs/plano/15-interacao-guiada.md` §1.1): what is on it
//! and what each key does. It draws nothing and does no I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyModifiers};
use yai_protocol::{Answer, Language, Question, QuestionId, QuestionKind};

use super::markdown::visible;

/// A row the focus can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Option(usize),
    /// The line for one's own words.
    Other,
    Skip,
    /// In the review: one question, then sending them all.
    Summary(usize),
    Send,
}

/// What is written and marked for one question, sent or not.
#[derive(Debug, Clone, Default)]
struct Draft {
    marked: BTreeSet<usize>,
    text: String,
    answer: Option<Answer>,
    /// Changed since that answer was given.
    changed: bool,
}

pub struct QuestionCard {
    pub id: QuestionId,
    questions: Vec<Question>,
    drafts: Vec<Draft>,
    /// The question on screen; past the last one, the review.
    at: usize,
    focus: usize,
    /// Since it was first drawn, or last typed at before it could be read.
    pub(crate) since: Instant,
    pub(crate) drawn: bool,
}

/// One line of the card, and how it stands out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Title,
    Plain,
    Focused,
    Hint,
}

fn say(language: Language, pt: &'static str, en: &'static str) -> &'static str {
    match language {
        Language::PtBr => pt,
        Language::En => en,
    }
}

/// An answer in a few words.
fn words(answer: Option<&Answer>, language: Language) -> String {
    let Some(answer) = answer else {
        return say(language, "(sem resposta)", "(no answer)").into();
    };
    if answer.skipped {
        return say(language, "(pulada)", "(skipped)").into();
    }
    let mut all: Vec<String> = answer.selected.iter().map(|s| visible(s)).collect();
    all.extend(answer.other_text.as_deref().map(visible));
    all.join(", ")
}

impl QuestionCard {
    pub fn new(id: QuestionId, questions: Vec<Question>) -> Self {
        let drafts = vec![Draft::default(); questions.len()];
        Self {
            id,
            questions,
            drafts,
            at: 0,
            focus: 0,
            since: Instant::now(),
            drawn: false,
        }
    }

    fn reviewing(&self) -> bool {
        self.at == self.questions.len()
    }

    fn rows(&self) -> Vec<Row> {
        let Some(question) = self.questions.get(self.at) else {
            let mut rows: Vec<Row> = (0..self.questions.len()).map(Row::Summary).collect();
            rows.push(Row::Send);
            return rows;
        };
        let text = question.kind == QuestionKind::Text;
        let options = if text { 0 } else { question.options.len() };
        let mut rows: Vec<Row> = (0..options).map(Row::Option).collect();
        if text || question.allow_other {
            rows.push(Row::Other);
        }
        rows.push(Row::Skip);
        rows
    }

    fn row(&self) -> Row {
        let rows = self.rows();
        rows[self.focus.min(rows.len() - 1)]
    }

    /// The questions and options in full, for the history and screen readers.
    pub fn transcript(&self, language: Language) -> String {
        let mut all = Vec::new();
        let total = self.questions.len();
        for (i, question) in self.questions.iter().enumerate() {
            let word = say(language, "Pergunta", "Question");
            let of = say(language, "de", "of");
            all.push(format!(
                "{word} {} {of} {total} · {}: {}",
                i + 1,
                visible(&question.header),
                visible(&question.question)
            ));
            for (n, option) in question.options.iter().enumerate() {
                let about = option.description.as_deref();
                let about = about.map_or_else(String::new, |d| format!(" — {}", visible(d)));
                all.push(format!("  {}. {}{about}", n + 1, visible(&option.label)));
            }
        }
        all.join("\n")
    }

    /// What was answered, one line per question.
    pub fn summary(&self, answers: &BTreeMap<String, Answer>, language: Language) -> String {
        let line = |q: &Question| {
            let answer = words(answers.get(&q.id), language);
            format!("{}: {answer}", visible(&q.header))
        };
        let all: Vec<String> = self.questions.iter().map(line).collect();
        all.join("\n")
    }

    fn answers(&self) -> BTreeMap<String, Answer> {
        let answer = |(q, d): (&Question, &Draft)| {
            let skipped = Answer {
                skipped: true,
                ..Answer::default()
            };
            (q.id.clone(), d.answer.clone().unwrap_or(skipped))
        };
        self.questions
            .iter()
            .zip(&self.drafts)
            .map(answer)
            .collect()
    }

    /// What was marked or typed counts, even when left without Enter.
    fn keep(&mut self) {
        let Some(question) = self.questions.get(self.at) else {
            return;
        };
        let draft = &mut self.drafts[self.at];
        if !std::mem::take(&mut draft.changed) {
            return;
        }
        let selected: Vec<String> = draft
            .marked
            .iter()
            .filter_map(|i| question.options.get(*i))
            .map(|o| o.label.clone())
            .collect();
        let typed = Some(draft.text.trim().to_owned()).filter(|t| !t.is_empty());
        let empty = selected.is_empty() && typed.is_none();
        draft.answer = if empty {
            None
        } else {
            Some(Answer {
                selected,
                other_text: typed,
                skipped: false,
            })
        };
    }

    fn go(&mut self, at: usize) {
        self.keep();
        self.at = at;
        self.focus = 0;
        if self.reviewing() {
            // Ready to send.
            self.focus = self.questions.len();
        }
    }

    /// On to the next question still open, the review, or the end.
    fn advance(&mut self) -> Option<BTreeMap<String, Answer>> {
        if self.questions.len() == 1 {
            return Some(self.answers());
        }
        let after = (self.at + 1..self.questions.len()).chain(0..self.at);
        let open = after.into_iter().find(|i| self.drafts[*i].answer.is_none());
        self.go(open.unwrap_or(self.questions.len()));
        None
    }

    fn settle(&mut self, answer: Answer) -> Option<BTreeMap<String, Answer>> {
        let draft = &mut self.drafts[self.at];
        draft.answer = Some(answer);
        draft.changed = false;
        self.advance()
    }

    /// The marked options and the typed words, if there is anything.
    fn confirm(&mut self) -> Option<BTreeMap<String, Answer>> {
        let question = &self.questions[self.at];
        let draft = &self.drafts[self.at];
        let selected: Vec<String> = draft
            .marked
            .iter()
            .filter_map(|i| question.options.get(*i))
            .map(|o| o.label.clone())
            .collect();
        let typed = Some(draft.text.trim().to_owned()).filter(|t| !t.is_empty());
        if selected.is_empty() && typed.is_none() {
            return None;
        }
        self.settle(Answer {
            selected,
            other_text: typed,
            skipped: false,
        })
    }

    fn choose(&mut self, option: usize) -> Option<BTreeMap<String, Answer>> {
        let question = &self.questions[self.at];
        let label = question.options.get(option)?.label.clone();
        if question.multi_select {
            self.drafts[self.at].changed = true;
            let marked = &mut self.drafts[self.at].marked;
            if !marked.remove(&option) {
                marked.insert(option);
            }
            return None;
        }
        self.settle(Answer {
            selected: vec![label],
            ..Answer::default()
        })
    }

    /// Returns the answers once there is nothing left to ask.
    pub fn key(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<BTreeMap<String, Answer>> {
        let rows = self.rows();
        let row = self.row();
        match code {
            KeyCode::Up => self.focus = self.focus.min(rows.len() - 1).saturating_sub(1),
            KeyCode::Down => self.focus = (self.focus + 1).min(rows.len() - 1),
            KeyCode::Left => self.go(self.at.saturating_sub(1)),
            KeyCode::Right if self.questions.len() > 1 => {
                self.go((self.at + 1).min(self.questions.len()));
            }
            KeyCode::Esc if self.reviewing() => self.go(self.at - 1),
            KeyCode::Esc => {
                return self.settle(Answer {
                    skipped: true,
                    ..Answer::default()
                });
            }
            // The ghost text of a free answer.
            KeyCode::Tab if row == Row::Other && self.drafts[self.at].text.is_empty() => {
                if let Some(guess) = self.questions[self.at].suggested.clone() {
                    self.type_text(&visible(&guess));
                }
            }
            KeyCode::Char(c) if row == Row::Other => self.type_text(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace if row == Row::Other => {
                let draft = &mut self.drafts[self.at];
                draft.changed |= draft.text.pop().is_some();
            }
            KeyCode::Char(' ') => {
                if let Row::Option(i) = row
                    && self.questions[self.at].multi_select
                {
                    return self.choose(i);
                }
            }
            KeyCode::Char(c @ '1'..='9') if !modifiers.contains(KeyModifiers::CONTROL) => {
                let n = usize::from(c as u8 - b'1');
                if rows.contains(&Row::Option(n)) {
                    self.focus = n;
                    return self.choose(n);
                }
            }
            KeyCode::Enter => match row {
                Row::Option(i) if self.questions[self.at].multi_select => {
                    // Enter on an unmarked list takes the one in front.
                    let draft = &mut self.drafts[self.at];
                    if draft.marked.is_empty() && draft.text.trim().is_empty() {
                        draft.marked.insert(i);
                    }
                    return self.confirm();
                }
                Row::Option(i) => return self.choose(i),
                Row::Other => return self.confirm_other(),
                Row::Skip => {
                    return self.settle(Answer {
                        skipped: true,
                        ..Answer::default()
                    });
                }
                Row::Summary(i) => self.go(i),
                Row::Send => return Some(self.answers()),
            },
            _ => {}
        }
        None
    }

    fn confirm_other(&mut self) -> Option<BTreeMap<String, Answer>> {
        if self.questions[self.at].multi_select {
            return self.confirm();
        }
        let typed = self.drafts[self.at].text.trim().to_owned();
        if typed.is_empty() {
            return None;
        }
        self.settle(Answer {
            other_text: Some(typed),
            ..Answer::default()
        })
    }

    /// Pasted or typed text, which only the free line takes.
    pub fn type_text(&mut self, text: &str) {
        const MAX: usize = 2000;
        if !self.reviewing() && self.row() == Row::Other {
            let draft = &mut self.drafts[self.at];
            draft.changed = true;
            let room = MAX.saturating_sub(draft.text.chars().count());
            draft.text.extend(
                text.chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .take(room),
            );
        }
    }

    /// The lines of the card, and which of them has the focus.
    pub fn lines(&self, language: Language) -> (Vec<Line>, usize) {
        let line = |text: String, kind: Kind| Line { text, kind };
        let total = self.questions.len();
        let mut out = Vec::new();
        let mut focused = 0;
        let question = self.questions.get(self.at);
        let title = match question {
            Some(q) => {
                let count = match total {
                    1 => String::new(),
                    _ => format!(
                        "  ‹ {} {} {total} ›",
                        self.at + 1,
                        say(language, "de", "of")
                    ),
                };
                format!("[{}] {}{count}", visible(&q.header), visible(&q.question))
            }
            None => say(language, "Revise as respostas", "Review your answers").to_owned(),
        };
        out.push(line(title, Kind::Title));
        let draft = self.drafts.get(self.at);
        for row in self.rows() {
            let is_focused = row == self.row();
            let text = match (row, question, draft) {
                (Row::Option(i), Some(q), Some(d)) => {
                    let option = &q.options[i];
                    let mark = match (q.multi_select, d.marked.contains(&i)) {
                        (false, _) => String::new(),
                        (true, true) => "[x] ".into(),
                        (true, false) => "[ ] ".into(),
                    };
                    let about = option.description.as_deref();
                    let about = about.map_or_else(String::new, |d| format!(" — {}", visible(d)));
                    let chosen = !q.multi_select
                        && d.answer
                            .as_ref()
                            .is_some_and(|a| a.selected.contains(&option.label));
                    let chosen = if chosen { " ✓" } else { "" };
                    format!("{mark}{}. {}{chosen}{about}", i + 1, visible(&option.label))
                }
                (Row::Other, Some(q), Some(d)) => {
                    let label = match q.kind {
                        QuestionKind::Text => say(language, "Resposta", "Answer"),
                        QuestionKind::Choice => say(language, "Outro", "Other"),
                    };
                    match (d.text.is_empty(), &q.suggested) {
                        (true, Some(guess)) if is_focused => {
                            format!("✎ {label}: {} [Tab]", visible(guess))
                        }
                        (true, _) if !is_focused => format!("✎ {label}…"),
                        _ => format!("✎ {label}: {}", visible(&d.text)),
                    }
                }
                (Row::Skip, ..) => say(language, "Pular", "Skip").to_owned(),
                (Row::Summary(i), ..) => {
                    let header = visible(&self.questions[i].header);
                    let answer = words(self.drafts[i].answer.as_ref(), language);
                    format!("{}. {header}: {answer}", i + 1)
                }
                (Row::Send, ..) => say(language, "Enviar respostas", "Send answers").to_owned(),
                _ => continue,
            };
            if is_focused {
                focused = out.len();
            }
            let kind = if is_focused {
                Kind::Focused
            } else {
                Kind::Plain
            };
            let mark = if is_focused { "› " } else { "  " };
            out.push(line(format!("{mark}{text}"), kind));
        }
        let hint = match question {
            None => say(
                language,
                "↑↓ navegar · Enter editar ou enviar · Esc voltar",
                "↑↓ move · Enter edit or send · Esc back",
            ),
            Some(q) if q.multi_select => say(
                language,
                "Espaço marcar · Enter ok · Esc pular · Ctrl+C interrompe",
                "Space mark · Enter ok · Esc skip · Ctrl+C interrupts",
            ),
            Some(_) => say(
                language,
                "↑↓ navegar · Enter ok · Esc pular · Ctrl+C interrompe",
                "↑↓ move · Enter ok · Esc skip · Ctrl+C interrupts",
            ),
        };
        out.push(line(hint.to_owned(), Kind::Hint));
        (out, focused)
    }
}
