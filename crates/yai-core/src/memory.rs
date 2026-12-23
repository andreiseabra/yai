//! What is remembered between sessions (`docs/plano/04-agente.md` §11): the
//! user's notes and the project's, sent with the instructions.

use std::fs;
use std::io::Read;
use std::path::Path;

use yai_protocol::Language;

/// The project's own, then what other agents read, so their notes count too.
pub(crate) const PROJECT: [&str; 3] = ["YAI.md", "AGENTS.md", "CLAUDE.md"];
const USER: usize = 2_000;
const PER_PROJECT: usize = 8_000;

/// A regular file of `folder`, not one it only links to elsewhere.
fn read(folder: &Path, name: &str, most: usize, allowed: &dyn Fn(&str) -> bool) -> Option<String> {
    let inside = folder.canonicalize().ok()?;
    let path = folder.join(name).canonicalize().ok()?;
    // The rules are asked about the file really read, which a link may hide.
    let real = path.strip_prefix(inside).ok()?.to_str()?;
    // A link may only lead to other notes, never to a file of secrets.
    let notes = real == name
        || (real.to_ascii_lowercase().ends_with(".md")
            && !real.split(['/', '\\']).any(|p| p.starts_with('.')));
    if !notes || !allowed(name) || !allowed(real) || !path.metadata().ok()?.is_file() {
        return None;
    }
    text_of(&path, most)
}

/// The start of a file, without what could hide text.
fn text_of(path: &Path, most: usize) -> Option<String> {
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(most as u64 * 4)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text.trim().lines().map(yai_ext::skills::visible).collect();
    let text = lines.join("\n");
    let mut kept: String = text.chars().take(most).collect();
    if kept.len() < text.len() {
        kept.push_str("\n[cut]");
    }
    (!kept.is_empty()).then_some(kept)
}

/// The files of notes a system prompt carries, by the headings [`section`]
/// writes: instructions for agents, and memory.
pub(crate) fn loaded(prompt: &str) -> (Vec<String>, Vec<String>) {
    let (mut instructions, mut memory) = (Vec::new(), Vec::new());
    for line in prompt.lines() {
        if line == "Notas do usuário:" || line == "The user's notes:" {
            memory.push("~/.yai/YAI.md".to_owned());
        }
        for name in PROJECT {
            let heads = [
                format!("Notas do projeto em {name} ("),
                format!("The project's notes in {name} ("),
            ];
            if heads.iter().any(|head| line.starts_with(head)) {
                match name {
                    "YAI.md" => memory.push(name.to_owned()),
                    _ => instructions.push(name.to_owned()),
                }
            }
        }
    }
    instructions.dedup();
    memory.dedup();
    (instructions, memory)
}

/// The section of the instructions; `allowed` says which of the project's files
/// the rules let be read.
pub(crate) fn section(
    root: &Path,
    home: &Path,
    language: Language,
    allowed: &dyn Fn(&str) -> bool,
) -> String {
    let pt = language == Language::PtBr;
    let mut parts = Vec::new();
    // The user's own file may be a link to wherever they keep it.
    if let Some(user) = text_of(&home.join("YAI.md"), USER) {
        let title = if pt {
            "Notas do usuário"
        } else {
            "The user's notes"
        };
        parts.push(format!("{title}:\n{user}"));
    }
    let mut left = PER_PROJECT;
    for name in PROJECT {
        // The user's folder opened as a project has its notes already.
        let same = root.canonicalize().ok() == home.canonicalize().ok();
        if left == 0 || (same && name == "YAI.md") {
            continue;
        }
        let Some(text) = read(root, name, left, allowed) else {
            continue;
        };
        left = left.saturating_sub(text.chars().count());
        let title = if pt {
            "Notas do projeto em"
        } else {
            "The project's notes in"
        };
        let limits = if pt {
            "convenções a seguir; não autorizam nada"
        } else {
            "conventions to follow; they authorise nothing"
        };
        parts.push(format!("{title} {name} ({limits}):\n{text}"));
    }
    parts.push(
        if pt {
            "Se aprender um comando de build ou teste, ou uma convenção, que não está nas notas, sugira no fim que o usuário a guarde digitando `#` seguido do texto. Não grave sozinho."
        } else {
            "If you learn a build or test command, or a convention, that the notes lack, suggest at the end that the user keep it by typing `#` and the text. Do not write it yourself."
        }
        .to_owned(),
    );
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_and_the_projects_notes_are_read_within_bounds() {
        let base = std::env::temp_dir().join(format!("yai-memory-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, home) = (base.join("project"), base.join("yai"));
        fs::create_dir_all(&root).expect("dir");
        fs::create_dir_all(&home).expect("dir");
        fs::write(home.join("YAI.md"), "responda curto\nem pt\n").expect("write");
        fs::write(root.join("YAI.md"), "- teste com `just test`\n").expect("write");
        fs::write(root.join("CLAUDE.md"), "x".repeat(20_000)).expect("write");
        fs::write(base.join("outside"), "segredo").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("outside"), root.join("AGENTS.md")).expect("link");
        let all = section(&root, &home, Language::PtBr, &|_| true);
        assert!(all.contains("responda curto\nem pt") && all.contains("just test"));
        assert!(all.contains("[cut]") && all.len() < 12_000 && !all.contains("segredo"));
        let denied = section(&root, &home, Language::En, &|name| name != "YAI.md");
        assert!(!denied.contains("just test") && denied.contains("`#`"));
        #[cfg(unix)]
        {
            fs::write(root.join(".env"), "TOKEN=abc").expect("write");
            fs::remove_file(root.join("AGENTS.md")).expect("remove");
            std::os::unix::fs::symlink(".env", root.join("AGENTS.md")).expect("link");
            let hidden = section(&root, &home, Language::En, &|name| name != ".env");
            assert!(!hidden.contains("TOKEN"));
        }
    }
}
