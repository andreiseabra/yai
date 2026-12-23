//! Hides what looks like a key in a command or an address, before it is put on
//! a screen. It errs towards hiding: what was masked is read in its file.

const MASK: &str = "***";

/// Names whose value is a secret.
fn secret_name(name: &str) -> bool {
    let name = name
        .trim_start_matches(['-', '$'])
        .trim_end_matches(':')
        .to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "apikey",
        "api_key",
        "api-key",
        "access_key",
        "access-key",
        "private_key",
        "private-key",
        "credential",
        "cookie",
        "authorization",
    ]
    .iter()
    .any(|part| name.contains(part))
        || ["_key", "-key", "_pwd", "_pat", "_auth", "-auth"]
            .iter()
            .any(|end| name.ends_with(end))
        || ["key", "auth", "pwd", "pat", "sig"].contains(&name.as_str())
}

/// Something that reads like a key by itself.
fn is_key(text: &str) -> bool {
    const STARTS: [&str; 15] = [
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghs_",
        "ghr_",
        "ghu_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "AKIA",
        "AIza",
        "eyJ",
    ];
    let known = text.len() >= 12 && STARTS.iter().any(|start| text.starts_with(start));
    let random = text.len() >= 20
        && text.chars().any(|c| c.is_ascii_digit())
        && text.chars().any(|c| c.is_ascii_alphabetic())
        && text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|run| run.len() >= 12);
    known || random
}

fn keys(text: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+');
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars().map(Some).chain([None]) {
        match c {
            Some(c) if part(c) => word.push(c),
            _ => {
                out.push_str(if is_key(&word) { MASK } else { &word });
                word.clear();
                out.extend(c);
            }
        }
    }
    out
}

/// An address without user, query and fragment, keys in its path masked.
pub fn url(address: &str) -> String {
    let address = address.split(['?', '#']).next().unwrap_or_default();
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), address),
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let mut secret = false;
    let path: Vec<String> = path
        .split('/')
        .map(|part| {
            let hide = secret && !part.is_empty();
            secret = secret_name(part);
            if hide { MASK.to_owned() } else { keys(part) }
        })
        .collect();
    format!("{scheme}{host}{}", path.join("/"))
}

fn is_address(word: &str) -> bool {
    word.contains("://")
        || word
            .split_once('@')
            .is_some_and(|(user, _)| user.contains(':'))
        || word
            .split_once('?')
            .is_some_and(|(_, query)| query.contains('='))
}

/// Reads words in order: a flag may announce that the next one is a secret.
#[derive(Default)]
pub struct Masker {
    next: bool,
    user: bool,
}

impl Masker {
    fn word(&mut self, word: &str) -> String {
        let lower = word.to_ascii_lowercase();
        let scheme = ["bearer", "basic", "token"].contains(&lower.as_str());
        if std::mem::take(&mut self.next) {
            self.next = scheme;
            return if scheme { word } else { MASK }.to_owned();
        }
        if std::mem::take(&mut self.user) && word.contains(':') {
            return MASK.to_owned();
        }
        if is_address(word) {
            return url(word);
        }
        if let Some((name, value)) = word.split_once('=') {
            if secret_name(name) {
                self.next = value.is_empty();
                let value = if value.is_empty() { "" } else { MASK };
                return format!("{name}={value}");
            }
            return format!("{}={}", keys(name), keys(value));
        }
        if let Some((name, value)) = word.split_once(':')
            && secret_name(name)
        {
            self.next = value.is_empty();
            let value = if value.is_empty() { "" } else { MASK };
            return format!("{name}:{value}");
        }
        self.user = word == "-u" || word == "--user";
        self.next = lower == "bearer" || (word.starts_with('-') && secret_name(word));
        keys(word)
    }

    /// A command line, or one argument of it; what separates words is kept.
    pub fn text(&mut self, text: &str) -> String {
        let mut out = String::new();
        let mut word = String::new();
        for c in text.chars().map(Some).chain([None]) {
            match c {
                Some(c) if !(c.is_whitespace() || matches!(c, '"' | '\'' | '|' | ';')) => {
                    word.push(c);
                }
                _ => {
                    if !word.is_empty() {
                        out.push_str(&self.word(&word));
                        word.clear();
                    }
                    out.extend(c);
                }
            }
        }
        out
    }
}

/// The arguments of a program, read one after the other.
pub fn args(args: &[String]) -> Vec<String> {
    let mut masker = Masker::default();
    args.iter().map(|arg| masker.text(arg)).collect()
}

/// A command line of a shell.
pub fn command(command: &str) -> String {
    Masker::default().text(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_commands_are_left_alone() {
        for text in [
            "cargo fmt --all",
            "git push -u origin main",
            "python3 mcp/exemplo/server.py",
            "npx @modelcontextprotocol/server-filesystem .",
            "cargo test auth",
            "git clone git@github.com:a/b.git",
        ] {
            assert_eq!(command(text), text);
        }
    }
}
