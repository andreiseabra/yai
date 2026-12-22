//! `/commands` and the lists the user picks from: files after `@` and earlier
//! messages (`docs/plano/12-cli.md` §4.2–4.3).

use fuzzy_matcher::FuzzyMatcher;
use fuzzy_matcher::skim::SkimMatcherV2;
use yai_core::PastTurn;
use yai_protocol::Language;

/// Files offered at once.
pub const MATCHES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Help,
    Model,
    Mode,
    Plan,
    Permissions,
    Context,
    Compact,
    Usage,
    Memory,
    Clear,
    Undo,
    Agents,
    Mcp,
    Explore,
    Implement,
    Review,
    Exit,
    /// Listed in the plan, built in a later task.
    Soon,
}

/// Portuguese name, English alias and what it does in each language.
const COMMANDS: &[(Command, &str, &str, &str, &str)] = &[
    (Command::Help, "ajuda", "help", "esta lista", "this list"),
    (
        Command::Model,
        "modelo",
        "model",
        "modelo em uso",
        "model in use",
    ),
    (
        Command::Mode,
        "modo",
        "mode",
        "modo de permissão: manual, edicoes ou planejar",
        "permission mode: manual, edits or plan",
    ),
    (
        Command::Plan,
        "plano",
        "plan",
        "muda para Planejar; com uma tarefa, escreve o plano",
        "switches to Plan; with a task, writes the plan",
    ),
    (
        Command::Explore,
        "explorar",
        "explore",
        "entende o código e pergunta, sem mudar nada",
        "understands the code and asks, changing nothing",
    ),
    (
        Command::Implement,
        "implementar",
        "implement",
        "aprova e executa o plano",
        "approves and carries out the plan",
    ),
    (
        Command::Review,
        "revisar",
        "review",
        "revisão independente do que mudou",
        "independent review of what changed",
    ),
    (
        Command::Permissions,
        "permissoes",
        "permissions",
        "o que o modo atual libera",
        "what the current mode allows",
    ),
    (
        Command::Context,
        "contexto",
        "context",
        "uso da janela de contexto",
        "context window use",
    ),
    (
        Command::Compact,
        "compactar",
        "compact",
        "resume a conversa para liberar contexto",
        "summarises the conversation to free context",
    ),
    (
        Command::Usage,
        "uso",
        "usage",
        "tokens, velocidade e tempo",
        "tokens, speed and time",
    ),
    (
        Command::Memory,
        "memoria",
        "memory",
        "mostra o YAI.md (#texto acrescenta)",
        "shows YAI.md (#text adds)",
    ),
    (
        Command::Clear,
        "limpar",
        "clear",
        "começa uma conversa nova",
        "starts a new conversation",
    ),
    (
        Command::Undo,
        "desfazer",
        "undo",
        "volta a última mensagem e os arquivos dela",
        "takes back the last message and its files",
    ),
    (
        Command::Agents,
        "agentes",
        "agents",
        "agentes personalizados",
        "custom agents",
    ),
    (
        Command::Mcp,
        "mcp",
        "mcp",
        "servidores MCP conectados",
        "connected MCP servers",
    ),
    (Command::Exit, "sair", "exit", "sai", "quits"),
    (Command::Soon, "perfil", "profile", "", ""),
    (Command::Soon, "skills", "skills", "", ""),
    (Command::Soon, "celular", "phone", "", ""),
    (Command::Soon, "doctor", "doctor", "", ""),
];

/// The command `text` asks for and its argument. A path such as `/tmp/a` is
/// not one.
pub fn parse(text: &str) -> Option<(Option<Command>, &str)> {
    let rest = text.trim().strip_prefix('/')?;
    if rest.contains('\n') {
        return None;
    }
    let (name, argument) = rest.split_once(' ').unwrap_or((rest, ""));
    if name.is_empty() || !name.chars().all(char::is_alphabetic) {
        return None;
    }
    let name = name.to_lowercase();
    let found = COMMANDS.iter().find(|c| {
        c.1 == name
            || c.2 == name
            || (c.0 == Command::Exit && name == "quit")
            || (c.0 == Command::Plan && name == "planejar")
    });
    Some((found.map(|c| c.0), argument.trim()))
}

pub fn help(language: Language) -> String {
    let portuguese = language == Language::PtBr;
    let mut lines: Vec<String> = COMMANDS
        .iter()
        .filter(|c| c.0 != Command::Soon)
        .map(|c| match portuguese {
            true => format!("/{} — {}", c.1, c.3),
            false => format!("/{} — {}", c.2, c.4),
        })
        .collect();
    let soon: Vec<String> = COMMANDS
        .iter()
        .filter(|c| c.0 == Command::Soon)
        .map(|c| format!("/{}", if portuguese { c.1 } else { c.2 }))
        .collect();
    let label = if portuguese {
        "Em breve"
    } else {
        "Coming soon"
    };
    lines.push(format!("{label}: {}", soon.join(" ")));
    let keys = match portuguese {
        true => {
            "@arquivo anexa · !comando roda no shell · #texto guarda na memória · Esc Esc volta a uma mensagem"
        }
        false => {
            "@file attaches · !command runs in the shell · #text goes to memory · Esc Esc goes back to a message"
        }
    };
    lines.push(keys.to_owned());
    lines.join("\n")
}

/// The list open over the input.
pub enum Menu {
    /// Paths that match what follows the `@`.
    Files {
        matches: Vec<String>,
        selected: usize,
    },
    Turns {
        turns: Vec<PastTurn>,
        selected: usize,
    },
    /// Whether going back also puts the files back.
    Confirm { index: usize, files: Vec<String> },
}

/// The best matches first; with nothing typed yet, the first files.
pub fn search(all: &[String], query: &str) -> Vec<String> {
    let matcher = SkimMatcherV2::default();
    let mut scored: Vec<(i64, &String)> = all
        .iter()
        .filter_map(|path| Some((matcher.fuzzy_match(path, query)?, path)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.len().cmp(&b.1.len())));
    scored
        .into_iter()
        .take(MATCHES)
        .map(|(_, path)| path.clone())
        .collect()
}
