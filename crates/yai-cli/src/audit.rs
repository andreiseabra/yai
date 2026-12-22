//! `yai audit`: what the agent did, and undoing it (`docs/plano/10-permissoes.md` §8).

use std::process::ExitCode;

use clap::ArgMatches;
use yai_core::audit::{self, AuditError, Entry, Filter};
use yai_protocol::Language;

use crate::models;

pub fn run(matches: &ArgMatches, language: Language) -> ExitCode {
    let pt = language == Language::PtBr;
    let Some(home) = models::home() else {
        eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
        return ExitCode::from(3);
    };
    let failed = |error: AuditError| {
        let message = match error {
            AuditError::Unknown(id) if pt => format!("não existe a ação {id}"),
            AuditError::Nothing(id) if pt => format!("não há o que desfazer na ação {id}"),
            other => other.to_string(),
        };
        eprintln!("{}", audit::printable(&message));
        ExitCode::from(1)
    };
    if let Some(("undo", undo)) = matches.subcommand() {
        let id = undo.get_one::<i64>("id").copied().unwrap_or_default();
        return match audit::undo(&home, id) {
            Ok(restored) => {
                let what = if pt { "Restaurado" } else { "Restored" };
                println!("{what}: {}", audit::printable(&restored.join(", ")));
                ExitCode::SUCCESS
            }
            Err(error) => failed(error),
        };
    }
    let text = |name: &str| matches.get_one::<String>(name).cloned();
    let here = matches.get_flag("here").then(|| {
        let folder = std::env::current_dir().unwrap_or_default();
        let folder = folder.canonicalize().unwrap_or(folder);
        folder.to_string_lossy().into_owned()
    });
    let filter = Filter {
        session: text("session"),
        workspace: here,
        tool: text("tool"),
        outcome: text("result"),
        limit: matches.get_one::<usize>("limit").copied().unwrap_or(50),
    };
    match audit::list(&home, &filter) {
        Ok(entries) if entries.is_empty() => {
            println!(
                "{}",
                if pt {
                    "Nada registrado."
                } else {
                    "Nothing recorded."
                }
            );
            ExitCode::SUCCESS
        }
        Ok(entries) => {
            for entry in &entries {
                print(entry, pt);
            }
            ExitCode::SUCCESS
        }
        Err(error) => failed(error),
    }
}

/// Two lines: what happened, and what decided it. `!` marks an action that no
/// mode releases by itself.
fn print(entry: &Entry, pt: bool) {
    let outcome = match entry.outcome.as_deref() {
        Some("ok") => "ok",
        Some("error") if pt => "erro",
        Some("denied") if pt => "negado",
        Some(other) => other,
        None if pt => "sem resultado",
        None => "no result",
    };
    let flag = if entry.flagged { "! " } else { "" };
    let undo = match entry.checkpoint {
        Some(_) if pt => format!(" · desfazer: yai audit undo {}", entry.id),
        Some(_) => format!(" · undo: yai audit undo {}", entry.id),
        None => String::new(),
    };
    println!(
        "{:>4}  {}  {outcome}  {flag}{} {}",
        entry.id, entry.at, entry.tool, entry.subject
    );
    println!(
        "      {} · {} · {} · {}{undo}",
        entry.rule,
        entry.mode,
        entry.session,
        audit::printable(&entry.workspace)
    );
}
