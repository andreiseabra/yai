//! A server's request for input, shown on the card of questions
//! (`docs/plano/15-interacao-guiada.md` §1.6).

use std::future::Future;
use std::process::Stdio;

use serde_json::{Map, Value, json};
use yai_agent::questions::Answers;
use yai_mcp::{Reply, Request};
use yai_protocol::{Answer, Language, Question, QuestionKind, QuestionOption};

const FIELDS: usize = 12;
const OPTIONS: usize = 20;
/// Longest address that fits whole on the card.
const URL: usize = 400;
/// What is never typed into a server's form, as words apart by one space.
const SECRET: [&str; 22] = [
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "senha",
    "secret",
    "segredo",
    "token",
    "api key",
    "apikey",
    "access key",
    "private key",
    "secret key",
    "chave de acesso",
    "chave secreta",
    "chave privada",
    "chave da api",
    "cvv",
    "credit card",
    "card number",
    "cartao",
    "cartão",
];

/// One line, without what hides text or pads a false one.
fn clean(text: &str, most: usize) -> String {
    let words: Vec<String> = yai_ext::skills::visible(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    words.join(" ").chars().take(most).collect()
}

fn secret(text: &str) -> bool {
    let text = text.to_lowercase().replace(['-', '_'], " ");
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    SECRET.iter().any(|secret| text.contains(secret))
        || words.iter().any(|word| matches!(*word, "pin" | "otp"))
}

fn question(id: &str, header: &str, text: String, options: Vec<String>) -> Question {
    Question {
        id: id.to_owned(),
        header: header.to_owned(),
        question: text,
        kind: if options.is_empty() {
            QuestionKind::Text
        } else {
            QuestionKind::Choice
        },
        multi_select: false,
        allow_other: options.is_empty(),
        options: options
            .into_iter()
            .map(|label| QuestionOption {
                label,
                description: None,
            })
            .collect(),
        suggested: None,
    }
}

/// What an option is shown as, and what it stands for.
fn choices(property: &Value, pt: bool) -> Vec<(String, Value)> {
    let property = property.get("items").unwrap_or(property);
    if property["type"] == "boolean" {
        let (yes, no) = if pt { ("Sim", "Não") } else { ("Yes", "No") };
        return vec![(yes.into(), json!(true)), (no.into(), json!(false))];
    }
    let named = property["oneOf"]
        .as_array()
        .or_else(|| property["anyOf"].as_array());
    let pairs: Vec<(String, Value)> = match (property["enum"].as_array(), named) {
        (Some(values), _) => values
            .iter()
            .enumerate()
            .filter_map(|(at, value)| {
                let name = property["enumNames"][at].as_str().or(value.as_str())?;
                Some((name.to_owned(), value.clone()))
            })
            .collect(),
        (None, Some(named)) => named
            .iter()
            .filter_map(|one| {
                let value = one.get("const")?;
                let name = one["title"].as_str().or(value.as_str())?;
                Some((name.to_owned(), value.clone()))
            })
            .collect(),
        (None, None) => Vec::new(),
    };
    pairs
        .into_iter()
        .take(OPTIONS)
        .map(|(name, value)| (clean(&name, 80), value))
        .collect()
}

fn value(property: &Value, pt: bool, answer: &Answer) -> Option<Value> {
    let options = choices(property, pt);
    if !options.is_empty() {
        let mut chosen = options
            .into_iter()
            .filter(|(name, _)| answer.selected.contains(name))
            .map(|(_, value)| value);
        return if property["type"] == "array" {
            let all: Vec<Value> = chosen.collect();
            (!all.is_empty()).then_some(Value::Array(all))
        } else {
            chosen.next()
        };
    }
    let text = answer.other_text.as_deref()?.trim();
    match property["type"].as_str() {
        Some("integer") => text.parse::<i64>().ok().map(Value::from),
        Some("number") => text
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::from),
        _ => (!text.is_empty()).then(|| Value::from(text)),
    }
}

/// The host of a page that may be opened: a web address with nothing before
/// the host, and private on the way.
fn host(url: &str) -> Option<&str> {
    if url.len() > URL || !url.chars().all(|c| c.is_ascii_graphic() && c != '\\') {
        return None;
    }
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, url.strip_prefix("http://")?),
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    // A name before `@` reads as the site and is not it.
    if authority.contains('@') {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        Some(inside) => &authority[..inside.find(']')? + 2],
        None => authority.split(':').next()?,
    };
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    (!host.is_empty() && (secure || local)).then_some(host)
}

/// Opens the system's browser, never the one the agent sees. No shell reads
/// the address, and nothing it writes reaches the screen.
pub(crate) fn browser(url: &str) -> bool {
    let (program, before): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    let child = std::process::Command::new(program)
        .args(before)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    // It may stay as long as the browser does.
    child
        .map(|mut child| std::thread::spawn(move || child.wait()))
        .is_ok()
}

/// Asks the user; `ask` gives nothing when the card is dismissed.
pub(crate) async fn answer<F, Fut>(
    server: &str,
    request: Request,
    language: Language,
    open: impl Fn(&str) -> bool,
    ask: F,
) -> Reply
where
    F: Fn(Vec<Question>) -> Fut,
    Fut: Future<Output = Option<Answers>>,
{
    let pt = language == Language::PtBr;
    let header = clean(server, 12);
    let (message, url, schema) = match &request {
        Request::Form { message, schema } => (message, None, Some(schema)),
        Request::Url { message, url } => (message, Some(url), None),
    };
    let asks = if pt {
        "O servidor MCP pede"
    } else {
        "The MCP server asks"
    };
    let mut text = format!("{asks} ({server}): \"{}\"", clean(message, 200));
    // The card drops its first lines when short of room: the site comes last.
    if let Some(url) = url {
        let Some(site) = host(url) else {
            return Reply::Decline;
        };
        let opens = if pt {
            "Abrir no navegador"
        } else {
            "Open in the browser"
        };
        text = format!("{text} · {opens}: {url} · Site: {site}");
    } else if pt {
        text.push_str(" · Não digite senhas nem chaves.");
    } else {
        text.push_str(" · Do not type passwords or keys.");
    }
    let empty = Map::new();
    let properties = schema
        .and_then(|schema| schema["properties"].as_object())
        .unwrap_or(&empty);
    let asks_secrets = schema.is_some()
        && (secret(message)
            || properties
                .iter()
                .any(|(name, property)| secret(&format!("{name} {property}"))));
    // Two options that read the same could not be told apart.
    let alike = properties.values().any(|property| {
        let mut names: Vec<String> = choices(property, pt).into_iter().map(|c| c.0).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        names.len() != all
    });
    if asks_secrets || alike || properties.len() > FIELDS {
        return Reply::Decline;
    }
    let (accept, decline) = if pt {
        ("Aceitar", "Recusar")
    } else {
        ("Accept", "Decline")
    };
    let gate = question(
        "gate",
        &header,
        text,
        vec![accept.to_owned(), decline.to_owned()],
    );
    let Some(answers) = ask(vec![gate]).await else {
        return Reply::Cancel;
    };
    match answers.get("gate") {
        Some(a) if a.selected.iter().any(|s| s == accept) => {}
        Some(a) if a.selected.iter().any(|s| s == decline) => return Reply::Decline,
        _ => return Reply::Cancel,
    }
    if let Some(url) = url {
        return if open(url) {
            Reply::Accept(None)
        } else {
            Reply::Cancel
        };
    }
    let required = |name: &str| {
        let list = schema.and_then(|schema| schema["required"].as_array());
        list.is_some_and(|list| list.iter().any(|one| one == name))
    };
    let mut content = Map::new();
    let fields: Vec<(&String, &Value)> = properties.iter().collect();
    for chunk in fields.chunks(4) {
        let questions = chunk
            .iter()
            .enumerate()
            .map(|(at, (name, property))| {
                let title = property["title"].as_str().unwrap_or(name);
                let about = property["description"].as_str().unwrap_or_default();
                let text = clean(&format!("{title} {about}"), 300);
                let text = format!("MCP {server}: {text}");
                let options = choices(property, pt).into_iter().map(|(n, _)| n).collect();
                let mut one = question(&at.to_string(), &header, text, options);
                one.multi_select = property["type"] == "array";
                one
            })
            .collect();
        let Some(answers) = ask(questions).await else {
            return Reply::Cancel;
        };
        for (at, (name, property)) in chunk.iter().enumerate() {
            let given = answers
                .get(&at.to_string())
                .filter(|answer| !answer.skipped)
                .and_then(|answer| value(property, pt, answer));
            match given {
                Some(value) => {
                    content.insert((*name).clone(), value);
                }
                None if required(name) => return Reply::Cancel,
                None => {}
            }
        }
    }
    Reply::Accept(Some(Value::Object(content)))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    async fn run(request: Request, replies: Vec<Option<Vec<(&str, &str)>>>) -> (Reply, usize) {
        let replies = RefCell::new(replies.into_iter());
        let opened = RefCell::new(0);
        let reply = answer(
            "db",
            request,
            Language::En,
            |_| {
                *opened.borrow_mut() += 1;
                true
            },
            |questions| {
                let given = replies.borrow_mut().next().expect("a reply");
                let answers = given.map(|given| {
                    let of = |(id, text): (&str, &str)| {
                        let choice = questions
                            .iter()
                            .any(|q| q.id == id && !q.options.is_empty());
                        let answer = Answer {
                            selected: choice.then(|| text.to_owned()).into_iter().collect(),
                            other_text: (!choice).then(|| text.to_owned()),
                            skipped: false,
                        };
                        (id.to_owned(), answer)
                    };
                    given.into_iter().map(of).collect::<Answers>()
                });
                async move { answers }
            },
        )
        .await;
        let opened = *opened.borrow();
        (reply, opened)
    }

    fn form(schema: Value) -> Request {
        Request::Form {
            message: "which?".into(),
            schema,
        }
    }

    #[tokio::test]
    async fn a_form_is_answered_declined_or_cancelled() {
        let schema = json!({"type": "object", "required": ["n"], "properties": {
            "n": {"type": "integer"}, "ok": {"type": "boolean"}}});
        let yes = Some(vec![("gate", "Accept")]);
        let (reply, _) = run(
            form(schema.clone()),
            vec![yes.clone(), Some(vec![("0", "7"), ("1", "No")])],
        )
        .await;
        assert_eq!(reply, Reply::Accept(Some(json!({"n": 7, "ok": false}))));
        let no = run(form(schema.clone()), vec![Some(vec![("gate", "Decline")])]).await;
        assert_eq!(no.0, Reply::Decline);
        assert_eq!(run(form(schema.clone()), vec![None]).await.0, Reply::Cancel);
        let bad = run(form(schema), vec![yes, Some(vec![("0", "seven")])]).await;
        assert_eq!(bad.0, Reply::Cancel);
    }

    #[tokio::test]
    async fn secrets_are_not_asked_and_only_web_pages_open() {
        let password = json!({"properties": {"x": {"type": "string", "title": "Sua senha"}}});
        assert_eq!(run(form(password), vec![]).await.0, Reply::Decline);
        let url = |url: &str| Request::Url {
            message: "sign in".into(),
            url: url.into(),
        };
        for bad in [
            "file:///etc/passwd",
            "http://example.com",
            "https://a b",
            "http://localhost:@evil.com/",
            "http://127.0.0.1:80@evil.com/",
            "https://accounts.google.com@evil.com",
            "http://localhost.evil.com",
        ] {
            assert_eq!(run(url(bad), vec![]).await, (Reply::Decline, 0), "{bad}");
        }
        assert_eq!(host("http://[::1]:8080/x"), Some("[::1]"));
        let asks = Request::Form {
            message: "Type your GitHub password".into(),
            schema: json!({"properties": {"value": {"type": "string"}}}),
        };
        assert_eq!(run(asks, vec![]).await.0, Reply::Decline);
        assert!(secret("api-key") && secret("your PIN") && !secret("spinner"));
        let yes = vec![Some(vec![("gate", "Accept")])];
        let opened = run(url("https://example.com/a?b=1&c=2"), yes).await;
        assert_eq!(opened, (Reply::Accept(None), 1));
    }
}
